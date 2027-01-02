//! Crash recovery snapshots kept beside the source project.
use crate::stage;
use anyhow::{Context, Result, ensure};
use opencuts_core::Project;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
};

#[derive(Deserialize, Serialize)]
struct Recovery {
    format_version: u32,
    source_name: String,
    base: Project,
    edited: Project,
    dismissed: bool,
}

/// Sidecar path for edits not yet saved to an `.ocproject` file.
pub fn recovery_path(path: &Path) -> PathBuf {
    path.with_extension("ocproject.recovery")
}

fn source_name(path: &Path) -> Result<String> {
    ensure!(
        path.extension().is_some_and(|value| value == "ocproject"),
        "Use .ocproject"
    );
    Ok(path
        .file_name()
        .context("Missing project file name")?
        .to_string_lossy()
        .into_owned())
}

fn read_sidecar(path: &Path) -> Result<Option<Recovery>> {
    let sidecar = recovery_path(path);
    ensure!(!sidecar.is_symlink(), "Recovery file must not be a link");
    let bytes = match fs::read(&sidecar) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    let recovery: Recovery = serde_json::from_slice(&bytes)
        .context("복구 파일 형식이 잘못되었습니다. 파일을 보존하고 원본 프로젝트를 여세요.")?;
    ensure!(recovery.format_version == 1, "Unknown recovery format");
    ensure!(
        recovery.source_name == source_name(path)?,
        "Recovery source mismatch"
    );
    recovery.base.validate()?;
    recovery.edited.validate()?;
    Ok(Some(recovery))
}

fn write_sidecar(path: &Path, recovery: &Recovery) -> Result<()> {
    let sidecar = recovery_path(path);
    let bytes = serde_json::to_vec(recovery)?;
    let temp = stage(&sidecar, &bytes)?;
    temp.persist(&sidecar)?;
    Ok(())
}

/// Write the current edit to a sidecar only while the opened base file is unchanged.
/// An unknown or malformed existing sidecar is preserved and causes an error.
pub fn write_recovery(edited: &Project, path: &Path, original: &[u8]) -> Result<()> {
    edited.validate()?;
    let name = source_name(path)?;
    ensure!(!path.is_symlink(), "Recovery source must not be a link");
    ensure!(
        fs::read(path)? == original,
        "프로젝트 파일이 다른 곳에서 바뀌었습니다. 복사본으로 저장하세요."
    );
    let base: Project = serde_json::from_slice(original)?;
    base.validate()?;
    read_sidecar(path)?;
    write_sidecar(
        path,
        &Recovery {
            format_version: 1,
            source_name: name,
            base,
            edited: edited.clone(),
            dismissed: false,
        },
    )
}

/// Return unsaved edits only when their base still matches the stored project.
pub fn read_recovery(path: &Path, stored: &Project) -> Result<Option<Project>> {
    Ok(read_sidecar(path)?
        .filter(|recovery| {
            !recovery.dismissed && recovery.base == *stored && recovery.edited != *stored
        })
        .map(|recovery| recovery.edited))
}

/// Keep the sidecar but suppress its offer until a new edit is autosaved.
pub fn dismiss_recovery(path: &Path) -> Result<()> {
    if let Some(mut recovery) = read_sidecar(path)? {
        recovery.dismissed = true;
        write_sidecar(path, &recovery)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{save, snapshot, update};

    #[test]
    fn sidecar_round_trip_and_dismissal_preserve_the_project() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("edit.ocproject");
        let stored = Project::default();
        save(&stored, &path)?;
        let (_, original) = snapshot(&path)?;
        let mut edited = stored.clone();
        edited.tracks[0].locked = true;
        write_recovery(&edited, &path, &original)?;
        assert_eq!(read_recovery(&path, &stored)?, Some(edited.clone()));
        assert_eq!(fs::read(&path)?, original);
        dismiss_recovery(&path)?;
        assert_eq!(read_recovery(&path, &stored)?, None);
        write_recovery(&edited, &path, &original)?;
        assert_eq!(read_recovery(&path, &stored)?, Some(edited.clone()));
        update(&edited, &path, &original)?;
        assert_eq!(read_recovery(&path, &edited)?, None);
        Ok(())
    }

    #[test]
    fn malformed_sidecar_is_not_overwritten() -> Result<()> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("edit.ocproject");
        let stored = Project::default();
        save(&stored, &path)?;
        let (_, original) = snapshot(&path)?;
        fs::write(recovery_path(&path), b"user data")?;
        assert!(write_recovery(&stored, &path, &original).is_err());
        assert_eq!(fs::read(recovery_path(&path))?, b"user data");
        assert_eq!(fs::read(path)?, original);
        Ok(())
    }
}

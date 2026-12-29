//! UTF-8 JSON project persistence.
use anyhow::{Result, ensure};
use opencuts_core::Project;
use std::{fs, io::Write, path::Path};
use tempfile::NamedTempFile;
/// Read a project and reject unknown versions or malformed edits.
pub fn load(path: &Path) -> Result<Project> {
    Ok(snapshot(path)?.0)
}
/// Create a new file exclusively. Existing targets are always preserved.
pub fn save(p: &Project, path: &Path) -> Result<()> {
    p.validate()?;
    ensure!(
        path.extension().is_some_and(|v| v == "ocproject"),
        "Use .ocproject"
    );
    let data = serde_json::to_vec_pretty(p)?;
    let f = stage(path, &data)?;
    f.persist_noclobber(path)?;
    Ok(())
}

fn stage(path: &Path, bytes: &[u8]) -> Result<NamedTempFile> {
    let folder = path
        .parent()
        .filter(|v| !v.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let mut file = NamedTempFile::new_in(folder)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    Ok(file)
}

/// Save an explicitly opened project atomically. Reject files changed since opening.
/// Returns the bytes for the next conflict check.
pub fn update(p: &Project, path: &Path, original: &[u8]) -> Result<Vec<u8>> {
    p.validate()?;
    ensure!(
        path.extension().is_some_and(|s| s == "ocproject"),
        "Use .ocproject"
    );
    ensure!(!path.is_symlink(), "Save a copy instead of writing a link");
    let data = serde_json::to_vec_pretty(p)?;
    let temp = stage(path, &data)?;
    ensure!(
        fs::read(path)? == original,
        "다른 곳에서 프로젝트를 수정했습니다. 다른 이름으로 저장하세요."
    );
    temp.persist(path)?;
    Ok(data)
}
/// Validate and retain the original project bytes for subsequent conflict checks.
pub fn snapshot(path: &Path) -> Result<(Project, Vec<u8>)> {
    let bytes = fs::read(path)?;
    let p: Project = serde_json::from_slice(&bytes)?;
    p.validate()?;
    Ok((p, bytes))
}

#[test]
fn save_and_conflict() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.ocproject");
    let p = Project::default();
    save(&p, &path)?;
    let (_, bytes) = snapshot(&path)?;
    assert!(save(&p, &path).is_err());
    update(&p, &path, &bytes)?;
    fs::write(&path, b"external")?;
    assert!(update(&p, &path, &bytes).is_err());
    assert_eq!(fs::read(path)?, b"external");
    Ok(())
}
#[test]
fn version_guard() {
    let p = Project {
        version: 2,
        ..Project::default()
    };
    assert!(p.validate().is_err());
}

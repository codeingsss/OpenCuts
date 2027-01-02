//! UTF-8 JSON project persistence.
mod recovery;
use anyhow::{Context, Result, ensure};
use opencuts_core::Project;
pub use recovery::{dismiss_recovery, read_recovery, recovery_path, write_recovery};
use std::{fs, io::Write, path::Path};
use tempfile::{Builder, NamedTempFile};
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

/// Export validated captions as UTF-8 SubRip to a fresh path, without replacing files.
pub fn save_srt(p: &Project, path: &Path) -> Result<()> {
    p.validate()?;
    ensure!(path.extension().is_some_and(|v| v == "srt"), "Use .srt");
    ensure!(!p.captions.is_empty(), "No captions to export");
    let data = opencuts_core::to_srt(&p.captions);
    stage(path, data.as_bytes())?.persist_noclobber(path)?;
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

fn backup(path: &Path, original: &[u8]) -> Result<()> {
    let folder = path
        .parent()
        .filter(|v| !v.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .join(".opencuts-backups");
    fs::create_dir_all(&folder)?;
    ensure!(!folder.is_symlink(), "Backup folder must not be a link");
    let prefix = format!(
        "{}-",
        path.file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .chars()
            .take(40)
            .collect::<String>()
    );
    let mut file = Builder::new()
        .prefix(&prefix)
        .suffix(".ocproject")
        .tempfile_in(folder)?;
    file.write_all(original)?;
    file.as_file().sync_all()?;
    file.keep()?;
    Ok(())
}

/// Save an explicitly opened project atomically. Reject files changed since opening.
/// Keeps the previous bytes in `.opencuts-backups` before replacing the file.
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
    backup(path, original).context(
        "프로젝트 백업을 만들 수 없습니다. 백업 폴더 권한과 여유 공간을 확인하거나 복사본으로 저장하세요.",
    )?;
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
    let backups = fs::read_dir(dir.path().join(".opencuts-backups"))?
        .map(|entry| entry.map(|value| value.path()))
        .collect::<Result<Vec<_>, _>>()?;
    assert_eq!(backups.len(), 1);
    assert_eq!(fs::read(&backups[0])?, bytes);
    fs::write(&path, b"external")?;
    assert!(update(&p, &path, &bytes).is_err());
    assert_eq!(fs::read(path)?, b"external");
    assert_eq!(
        fs::read_dir(dir.path().join(".opencuts-backups"))?.count(),
        1
    );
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

#[test]
fn legacy_project_file_opens_and_saves_new_markers() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("legacy.ocproject");
    let legacy = br#"{"version":1,"clips":[]}"#;
    fs::write(&path, legacy)?;
    let (project, original) = snapshot(&path)?;
    assert!(project.markers.is_empty());
    let edited = project.apply(opencuts_core::Command::AddMarker {
        at: 0,
        label: "첫 마커".into(),
    })?;
    let saved = update(&edited, &path, &original)?;
    assert_eq!(fs::read(&path)?, saved);
    assert_eq!(load(&path)?.markers, edited.markers);
    assert_eq!(
        fs::read_dir(dir.path().join(".opencuts-backups"))?.count(),
        1
    );
    Ok(())
}

#[test]
fn legacy_project_file_opens_and_saves_captions() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("legacy-captions.ocproject");
    fs::write(&path, br#"{"version":1,"clips":[]}"#)?;
    let (project, original) = snapshot(&path)?;
    assert!(project.captions.is_empty());
    let caption = opencuts_core::Caption {
        at: 0,
        end: 1_000_000_000,
        text: "안녕하세요".into(),
    };
    let edited = project.apply(opencuts_core::Command::AddCaption(caption.clone()))?;
    update(&edited, &path, &original)?;
    assert_eq!(load(&path)?.captions, [caption]);
    let srt_path = dir.path().join("captions.srt");
    save_srt(&edited, &srt_path)?;
    assert_eq!(
        opencuts_core::parse_srt(&fs::read_to_string(&srt_path)?)?,
        edited.captions
    );
    assert!(save_srt(&edited, &srt_path).is_err());
    Ok(())
}

#[test]
fn backup_failure_preserves_the_open_project() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.ocproject");
    let mut project = Project::default();
    save(&project, &path)?;
    let (_, original) = snapshot(&path)?;
    project.tracks[0].locked = true;
    fs::write(dir.path().join(".opencuts-backups"), b"occupied")?;
    assert!(update(&project, &path, &original).is_err());
    assert_eq!(fs::read(path)?, original);
    Ok(())
}

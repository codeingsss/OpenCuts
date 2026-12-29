//! UTF-8 JSON project persistence.
use anyhow::{Result, ensure};
use opencuts_core::Project;
use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::Path,
};
/// Read a project and reject unknown versions or malformed edits.
pub fn load(path: &Path) -> Result<Project> {
    let p: Project = serde_json::from_slice(&fs::read(path)?)?;
    p.validate()?;
    Ok(p)
}
/// Create a new file exclusively. Existing targets are always preserved.
pub fn save(p: &Project, path: &Path) -> Result<()> {
    p.validate()?;
    ensure!(
        path.extension().is_some_and(|v| v == "ocproject"),
        "Use .ocproject"
    );
    let data = serde_json::to_vec_pretty(p)?;
    let mut f = OpenOptions::new().write(true).create_new(true).open(path)?;
    f.write_all(&data)?;
    f.sync_all()?;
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

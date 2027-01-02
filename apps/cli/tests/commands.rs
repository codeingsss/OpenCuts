use anyhow::{Result, ensure};
use opencuts_core::Project;
use opencuts_project::{load, save};
use std::process::Command;

#[test]
fn catalog_and_stable_id_edit_use_the_same_core_path() -> Result<()> {
    let cli = env!("CARGO_BIN_EXE_opencuts-cli");
    let catalog = Command::new(cli).arg("commands").output()?;
    ensure!(catalog.status.success(), "command catalog failed");
    let specs: serde_json::Value = serde_json::from_slice(&catalog.stdout)?;
    ensure!(specs.as_array().is_some_and(|items| items.len() == 32));
    ensure!(
        specs
            .as_array()
            .is_some_and(|items| items.iter().any(|item| item["id"] == "marker.add"))
    );

    let dir = tempfile::tempdir()?;
    let original = dir.path().join("original.ocproject");
    let edited = dir.path().join("edited.ocproject");
    let legacy = dir.path().join("legacy.ocproject");
    let rejected = dir.path().join("rejected.ocproject");
    save(&Project::default(), &original)?;

    let status = Command::new(cli)
        .args([
            "edit-id",
            original.to_str().unwrap(),
            "marker.add",
            r#"{"at":0,"label":"Start"}"#,
            edited.to_str().unwrap(),
        ])
        .status()?;
    ensure!(status.success(), "stable ID edit failed");
    let status = Command::new(cli)
        .args([
            "edit",
            original.to_str().unwrap(),
            r#"{"AddMarker":{"at":0,"label":"Start"}}"#,
            legacy.to_str().unwrap(),
        ])
        .status()?;
    ensure!(status.success(), "legacy edit failed");
    ensure!(load(&edited)? == load(&legacy)?, "edit routes diverged");
    ensure!(
        load(&original)?.markers.is_empty(),
        "source project changed"
    );

    let failure = Command::new(cli)
        .args([
            "edit-id",
            original.to_str().unwrap(),
            "marker.unknown",
            "{}",
            rejected.to_str().unwrap(),
        ])
        .output()?;
    ensure!(!failure.status.success(), "unknown ID was accepted");
    ensure!(!rejected.exists(), "failed edit wrote a project");
    Ok(())
}

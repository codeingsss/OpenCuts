use anyhow::{Result, ensure};
use serde_json::{Value, json};
use std::{fs, process::Command};

#[test]
fn capcut_draft_inspector_reports_timing_without_media_details() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let file = dir.path().join("draft_content.json");
    fs::write(
        &file,
        serde_json::to_vec(&json!({
            "version": 360000,
            "new_version": "195.0.0",
            "duration": 5_000_000,
            "fps": "60.0",
            "tracks": [{
                "type": "video",
                "segments": [{
                    "source_timerange": {"start": 1_000_000, "duration": 10_000_000},
                    "target_timerange": {"start": 0, "duration": 5_000_000},
                    "speed": 2.0,
                    "render_index": 0,
                    "material_id": "secret-media-id",
                    "extra_material_refs": ["secret-speed-id"],
                    "keyframe_refs": []
                }]
            }],
            "materials": {
                "videos": [{"id":"secret-media-id", "path":"C:/private/secret.mp4"}],
                "speeds": [{"id":"secret-speed-id", "speed":2.0}],
                "C:/private/category": []
            },
            "keyframes": {"videos": []}
        }))?,
    )?;
    let cli = env!("CARGO_BIN_EXE_opencuts-cli");
    let output = Command::new(cli)
        .args(["inspect-capcut", file.to_str().unwrap()])
        .output()?;
    ensure!(output.status.success(), "inspector failed");
    let report: Value = serde_json::from_slice(&output.stdout)?;
    let segment = &report["tracks"][0]["segments"][0];
    ensure!(segment["source_to_target_ratio"] == 2.0);
    ensure!(segment["speed_material_matches"] == true);
    ensure!(segment["material_kind"] == "videos");
    ensure!(segment["referenced_material_kinds"] == json!(["speeds"]));
    ensure!(report["material_counts"]["other"] == 0);
    ensure!(report["fps"] == 60.0);
    let text = String::from_utf8(output.stdout)?;
    ensure!(!text.contains("private") && !text.contains("secret"));

    fs::write(&file, br#"{"version":360000,"tracks":[],"materials":{}}"#)?;
    let invalid = Command::new(cli)
        .args(["inspect-capcut", file.to_str().unwrap()])
        .output()?;
    ensure!(!invalid.status.success(), "missing duration was accepted");
    Ok(())
}

#[test]
fn capcut_snapshot_comparison_matches_segment_ids_without_revealing_them() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let before_path = dir.path().join("before.json");
    let after_path = dir.path().join("after.json");
    let before = json!({
        "id": "private-project-id",
        "version": 360000,
        "new_version": "195.0.0",
        "duration": 10_000_000,
        "fps": "30.0",
        "tracks": [{"type":"video", "segments":[{
            "id":"private-segment-id",
            "source_timerange":{"start":0,"duration":10_000_000},
            "target_timerange":{"start":0,"duration":10_000_000},
            "speed":1.0,
            "material_id":"private-media-id",
            "extra_material_refs":["private-speed-id"],
            "keyframe_refs":[]
        }]}],
        "materials":{
            "videos":[{"id":"private-media-id","path":"C:/private/video.mp4"}],
            "speeds":[{"id":"private-speed-id","speed":1.0}],
            "effects":[]
        },
        "keyframes":{"videos":[]}
    });
    let mut after = before.clone();
    after["duration"] = json!(5_000_000);
    after["tracks"][0]["segments"][0]["target_timerange"]["duration"] = json!(5_000_000);
    after["tracks"][0]["segments"][0]["speed"] = json!(2.0);
    after["materials"]["speeds"][0]["speed"] = json!(2.0);
    after["materials"]["effects"] = json!([{"id":"private-effect-id"}]);
    after["tracks"][0]["segments"][0]["extra_material_refs"] =
        json!(["private-speed-id", "private-effect-id"]);
    fs::write(&before_path, serde_json::to_vec(&before)?)?;
    fs::write(&after_path, serde_json::to_vec(&after)?)?;

    let cli = env!("CARGO_BIN_EXE_opencuts-cli");
    let output = Command::new(cli)
        .args([
            "compare-capcut",
            before_path.to_str().unwrap(),
            after_path.to_str().unwrap(),
        ])
        .output()?;
    ensure!(output.status.success(), "comparison failed");
    let report: Value = serde_json::from_slice(&output.stdout)?;
    ensure!(report["before_duration_raw"] == 10_000_000);
    ensure!(report["after_duration_raw"] == 5_000_000);
    ensure!(
        report["changed_segments"]
            .as_array()
            .is_some_and(|changes| changes.len() == 1)
    );
    ensure!(report["material_count_delta"]["effects"] == 1);
    ensure!(
        report["changed_segments"][0]["after"]["segment"]["referenced_material_kinds"]
            == json!(["speeds", "effects"])
    );
    ensure!(
        report["changed_segments"][0]["changed_fields"]
            .as_array()
            .is_some_and(|fields| fields.contains(&json!("extra_material_refs")))
    );
    let text = String::from_utf8(output.stdout)?;
    ensure!(!text.contains("private") && !text.contains("video.mp4"));

    let mut parameter_edit = after.clone();
    parameter_edit["materials"]["effects"][0]["intensity"] = json!(0.75);
    parameter_edit["config"] = json!({"export_range": {"start":0,"duration":5_000_000}});
    parameter_edit["keyframes"]["videos"] = json!([{"id":"private-keyframe-id"}]);
    fs::write(&before_path, serde_json::to_vec(&after)?)?;
    fs::write(&after_path, serde_json::to_vec(&parameter_edit)?)?;
    let output = Command::new(cli)
        .args([
            "compare-capcut",
            before_path.to_str().unwrap(),
            after_path.to_str().unwrap(),
        ])
        .output()?;
    ensure!(output.status.success(), "parameter comparison failed");
    let report: Value = serde_json::from_slice(&output.stdout)?;
    ensure!(report["material_changes"]["effects"]["modified"] == 1);
    ensure!(report["changed_keyframe_groups"] == json!(["videos"]));
    ensure!(report["changed_config_fields"] == json!(["export_range"]));
    ensure!(!String::from_utf8(output.stdout)?.contains("private"));

    after["id"] = json!("different-project");
    fs::write(&after_path, serde_json::to_vec(&after)?)?;
    let rejected = Command::new(cli)
        .args([
            "compare-capcut",
            before_path.to_str().unwrap(),
            after_path.to_str().unwrap(),
        ])
        .output()?;
    ensure!(!rejected.status.success(), "different drafts were compared");
    Ok(())
}

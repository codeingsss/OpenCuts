use anyhow::{Result, ensure};
use opencuts_core::{Command, Project};
use opencuts_media::Tools;
use opencuts_project::{load, save};
use std::process::Command as Process;

#[test]
fn project_round_trip() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("test.ocproject");
    let p = Project::default();
    save(&p, &path)?;
    assert!(save(&p, &path).is_err());
    assert_eq!(load(&path)?, p);
    std::fs::write(&path, r#"{"version":99,"clips":[]}"#)?;
    assert!(load(&path).is_err());
    Ok(())
}

#[test]
#[ignore = "Requires FFmpeg tools and software encoders"]
fn render_sequence() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("source test.mkv");
    ensure!(
        Process::new(tools.0.join("ffmpeg"))
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=s=320x180:r=30:d=2",
                "-f",
                "lavfi",
                "-i",
                "anullsrc=d=2",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "1:a",
                "-metadata:s:a:1",
                "title=Mic",
                "-c:v",
                "libx264",
                "-c:a",
                "aac"
            ])
            .arg(&input)
            .status()?
            .success(),
        "Fixture failed"
    );
    let clip = tools.probe(&input)?;
    assert_eq!(clip.audio, ["Audio 1", "Mic"]);
    let p = Project::default()
        .apply(Command::Append(clip))?
        .apply(Command::Trim {
            index: 0,
            start: 200_000_000,
            end: 1_800_000_000,
        })?
        .apply(Command::Split {
            index: 0,
            at: 1_000_000_000,
        })?;
    let path = dir.path().join("split.ocproject");
    save(&p, &path)?;
    let restored = load(&path)?;
    assert_eq!(p, restored);
    for (enc, codec) in [("libx264", "h264"), ("libx265", "hevc"), ("mpeg4", "mpeg4")] {
        let out = dir.path().join(format!("{enc}.mp4"));
        tools.export(&restored, enc, &out)?;
        assert!(tools.export(&restored, enc, &out).is_err());
        let result = tools.probe(&out)?;
        assert_eq!(result.codec, codec);
        assert_eq!(result.audio.len(), 1);
        assert!(result.duration.abs_diff(1_600_000_000) < 40_000_000);
        let info = Process::new(tools.0.join("ffprobe"))
            .args([
                "-v",
                "error",
                "-show_entries",
                "stream=start_time,duration",
                "-of",
                "json",
            ])
            .arg(&out)
            .output()?;
        ensure!(info.status.success(), "Cannot inspect output");
        let data: serde_json::Value = serde_json::from_slice(&info.stdout)?;
        println!("{codec}: {data}");
        for stream in data["streams"]
            .as_array()
            .ok_or_else(|| anyhow::anyhow!("No streams"))?
        {
            assert!(stream["start_time"].as_str().unwrap().parse::<f64>()?.abs() < 0.001);
        }
    }
    Ok(())
}

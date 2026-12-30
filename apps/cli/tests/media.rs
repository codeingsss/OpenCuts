use anyhow::{Result, ensure};
use opencuts_core::{Command, Project};
use opencuts_media::{Tools, preview::Pipe};
use opencuts_project::{load, save};
use std::{process::Command as Process, sync::mpsc::RecvTimeoutError, time::Duration};

fn receive(pipe: Pipe) -> Result<Vec<Vec<u8>>> {
    let mut chunks = Vec::new();
    loop {
        match pipe.blocks.recv_timeout(Duration::from_secs(5)) {
            Ok(frame) => chunks.push(frame?),
            Err(RecvTimeoutError::Disconnected) => return Ok(chunks),
            Err(error) => return Err(error.into()),
        }
    }
}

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

#[test]
#[ignore = "Requires installed FFmpeg tools and software encoders"]
fn image_and_audio_only_media() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let image = dir.path().join("still.png");
    let image_status = Process::new(tools.0.join("ffmpeg"))
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "color=c=red:s=320x180:r=1",
            "-frames:v",
            "1",
        ])
        .arg(&image)
        .status()?;
    ensure!(image_status.success(), "Image fixture failed");
    let mut still = tools.probe(&image)?;
    assert_eq!(still.kind, opencuts_core::MediaKind::Image);
    assert_eq!(still.duration, 5_000_000_000);
    assert!(tools.thumbnail(&still)?[0] > 240);
    assert!(tools.tile(&still, 3_000_000_000)?[0] > 240);
    still.end = 2_000_000_000;
    let still_project = Project::default().apply(Command::Append(still))?;
    let still_path = dir.path().join("still.ocproject");
    save(&still_project, &still_path)?;
    assert_eq!(load(&still_path)?, still_project);
    let still_frame = receive(tools.preview(&still_project, true)?)?;
    assert_eq!(still_frame.len(), 1);
    assert!(still_frame[0][0] > 240);
    let rendered_still = dir.path().join("still.mp4");
    tools.render(
        &still_project,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            ..Default::default()
        },
        &rendered_still,
    )?;
    let still_output = tools.probe(&rendered_still)?;
    assert_eq!(still_output.kind, opencuts_core::MediaKind::Video);
    assert!(still_output.duration.abs_diff(2_000_000_000) < 40_000_000);

    let audio = dir.path().join("audio-only.wav");
    let audio_status = Process::new(tools.0.join("ffmpeg"))
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&audio)
        .status()?;
    ensure!(audio_status.success(), "Audio fixture failed");
    let clip = tools.probe(&audio)?;
    assert_eq!(clip.kind, opencuts_core::MediaKind::Audio);
    assert_eq!(clip.audio.len(), 1);
    assert!(clip.duration.abs_diff(1_000_000_000) < 10_000_000);
    let audio_project = Project::default().apply(Command::Append(clip))?;
    let black = receive(tools.preview(&audio_project, true)?)?;
    assert_eq!(black.len(), 1);
    assert!(black[0].chunks_exact(3).all(|px| px.iter().all(|v| *v < 8)));
    let pcm = receive(tools.monitor(&audio_project, 0)?)?.concat();
    assert_eq!(pcm.len(), 48000 * 4);
    assert!(pcm.iter().any(|sample| *sample != 0));

    let rendered = dir.path().join("audio-with-black-video.mp4");
    tools.render(
        &audio_project,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            ..Default::default()
        },
        &rendered,
    )?;
    let encoded = tools.probe(&rendered)?;
    assert_eq!(encoded.kind, opencuts_core::MediaKind::Video);
    assert_eq!(encoded.audio.len(), 1);
    assert!(encoded.duration.abs_diff(1_000_000_000) < 40_000_000);
    Ok(())
}

#[test]
#[ignore = "Requires installed FFmpeg tools and software encoders"]
fn independent_video_lanes_composite_by_track_order() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let source = |name: &str, color: &str| -> Result<opencuts_core::Clip> {
        let path = dir.path().join(name);
        let status = Process::new(tools.0.join("ffmpeg"))
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("color=c={color}:s=320x180:r=30:d=2"))
            .args(["-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()?;
        ensure!(status.success(), "Video fixture failed");
        tools.probe(&path)
    };
    let lower = source("lower-blue.mp4", "blue")?;
    let upper = source("upper-red.mp4", "red")?;
    let project = Project::default()
        .apply(Command::Append(lower))?
        .apply(Command::Append(upper))?
        .apply(Command::AssignTrack { index: 1, track: 1 })?;
    assert_eq!(project.duration(), 2_000_000_000);
    let preview = receive(tools.preview(&project, true)?)?;
    assert_eq!(preview.len(), 1);
    assert!(
        preview[0][0] > preview[0][2],
        "V2 red clip should cover V1 blue"
    );

    let rendered = dir.path().join("composite.mp4");
    tools.render(
        &project,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            ..Default::default()
        },
        &rendered,
    )?;
    let sample = |at: &str| -> Result<Vec<u8>> {
        let out = Process::new(tools.0.join("ffmpeg"))
            .args(["-v", "error", "-ss", at, "-i"])
            .arg(&rendered)
            .args([
                "-frames:v",
                "1",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgb24",
                "pipe:1",
            ])
            .output()?;
        ensure!(out.status.success(), "Cannot sample rendered frame");
        Ok(out.stdout)
    };
    let upper_frame = sample("0.5")?;
    assert!(
        upper_frame[0] > upper_frame[2],
        "V2 must be composited above V1"
    );
    Ok(())
}

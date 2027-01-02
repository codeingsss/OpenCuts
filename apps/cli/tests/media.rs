use anyhow::{Result, ensure};
use opencuts_core::{Caption, Command, Project, TrackState};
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
    let clip = opencuts_core::Clip {
        timeline_start: None,
        track: 0,
        kind: opencuts_core::MediaKind::Video,
        path: std::env::current_exe()?,
        start: 0,
        end: 1_000_000_000,
        duration: 1_000_000_000,
        codec: "fixture".into(),
        audio: vec![],
        audio_edits: vec![],
        adjust: Default::default(),
    };
    let p = Project::default()
        .apply(Command::Append(clip))?
        .apply(Command::Place {
            index: 0,
            track: 2,
            start: 2_000_000_000,
        })?;
    save(&p, &path)?;
    assert!(save(&p, &path).is_err());
    assert_eq!(load(&path)?, p);
    std::fs::write(&path, r#"{"version":99,"clips":[]}"#)?;
    assert!(load(&path).is_err());
    Ok(())
}

#[test]
#[ignore = "Requires installed FFmpeg with subtitles filter and libx264"]
fn captions_appear_in_preview_and_export_at_the_same_time() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("black.mp4");
    ensure!(
        Process::new(tools.0.join("ffmpeg"))
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=black:s=320x180:r=30:d=2",
                "-c:v",
                "libx264"
            ])
            .arg(&source)
            .status()?
            .success(),
        "Fixture failed"
    );
    let project = Project::default()
        .apply(Command::Append(tools.probe(&source)?))?
        .apply(Command::AddCaption(Caption {
            at: 500_000_000,
            end: 1_500_000_000,
            text: "OpenCuts 자막".into(),
        }))?;
    let stored = dir.path().join("captions.ocproject");
    save(&project, &stored)?;
    assert_eq!(load(&stored)?, project);
    let preview = receive(tools.preview(&project, false)?)?;
    assert_eq!(preview.len(), 60);
    let active = preview[30].iter().filter(|byte| **byte > 50).count();
    assert!(active > 100, "Caption missing in preview");
    assert!(preview[5].iter().filter(|byte| **byte > 50).count() < 10);
    let target = dir.path().join("captioned.mp4");
    tools.render(
        &project,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            tracks: vec![],
            ..Default::default()
        },
        &target,
    )?;
    let frame = Process::new(tools.0.join("ffmpeg"))
        .args(["-v", "error", "-ss", "1", "-i"])
        .arg(&target)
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
    ensure!(frame.status.success(), "Cannot sample captioned export");
    assert!(frame.stdout.iter().filter(|byte| **byte > 50).count() > 20);
    let plain_target = dir.path().join("without-captions.mp4");
    tools.render(
        &project,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            tracks: vec![],
            burn_captions: false,
            ..Default::default()
        },
        &plain_target,
    )?;
    let plain = Process::new(tools.0.join("ffmpeg"))
        .args(["-v", "error", "-ss", "1", "-i"])
        .arg(&plain_target)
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
    ensure!(plain.status.success(), "Cannot sample plain export");
    assert!(plain.stdout.iter().filter(|byte| **byte > 50).count() < 10);
    let caption_only = Project::default().apply(Command::AddCaption(Caption {
        at: 0,
        end: 1_000_000_000,
        text: "자막만 있는 프로젝트".into(),
    }))?;
    let only_frame = receive(tools.preview(&caption_only, true)?)?;
    assert_eq!(only_frame.len(), 1);
    assert!(only_frame[0].iter().filter(|byte| **byte > 50).count() > 100);
    let only_target = dir.path().join("caption-only.mp4");
    tools.render(
        &caption_only,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            tracks: vec![],
            ..Default::default()
        },
        &only_target,
    )?;
    assert!(only_target.is_file());
    Ok(())
}

#[test]
#[ignore = "Requires installed FFmpeg with subtitles filter and libx264"]
fn overlapping_captions_remain_visible_in_preview_and_export() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let project = Project::default()
        .apply(Command::AddCaption(Caption {
            at: 0,
            end: 3_000_000_000,
            text: "A".into(),
        }))?
        .apply(Command::AddCaption(Caption {
            at: 1_000_000_000,
            end: 2_000_000_000,
            text: "B".into(),
        }))?;
    assert_eq!(project.duration(), 3_000_000_000);
    let preview_at = |time| -> Result<usize> {
        let slice = project.interval(time, time + 40_000_000)?;
        let frames = receive(tools.preview(&slice, true)?)?;
        ensure!(frames.len() == 1, "Missing caption preview frame");
        Ok(frames[0].iter().filter(|byte| **byte > 50).count())
    };
    let single = preview_at(2_500_000_000)?;
    let stacked = preview_at(1_500_000_000)?;
    ensure!(
        stacked > single + 20,
        "Overlapping caption is missing in preview"
    );
    let target = dir.path().join("overlapping.mp4");
    tools.render(
        &project,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            tracks: vec![],
            ..Default::default()
        },
        &target,
    )?;
    let sample = |time| -> Result<usize> {
        let output = Process::new(tools.0.join("ffmpeg"))
            .args(["-v", "error", "-ss", time, "-i"])
            .arg(&target)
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
        ensure!(output.status.success(), "Cannot sample caption export");
        Ok(output.stdout.iter().filter(|byte| **byte > 50).count())
    };
    let exported_stacked = sample("1.5")?;
    let exported_single = sample("2.5")?;
    ensure!(
        exported_stacked > exported_single + 20 && exported_single > 20,
        "Overlapping caption or later long caption is missing in export"
    );
    Ok(())
}

#[test]
#[ignore = "Requires installed FFmpeg tools and a software H.264 encoder"]
fn rolling_edit_changes_preview_at_the_new_boundary() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let mut clips = Vec::new();
    for color in ["blue", "red"] {
        let path = dir.path().join(format!("{color}.mp4"));
        ensure!(
            Process::new(tools.0.join("ffmpeg"))
                .args([
                    "-v",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    &format!("color=c={color}:s=320x180:r=30:d=3"),
                    "-c:v",
                    "libx264",
                ])
                .arg(&path)
                .status()?
                .success(),
            "Fixture failed"
        );
        clips.push(tools.probe(&path)?);
    }
    clips[0].end = 2_000_000_000;
    clips[1].start = 500_000_000;
    clips[1].end = 1_500_000_000;
    clips[1].timeline_start = Some(2_000_000_000);
    let project = Project::default()
        .apply(Command::Append(clips.remove(0)))?
        .apply(Command::Append(clips.remove(0)))?;
    let rolled = project.apply(Command::Roll {
        left: 0,
        right: 1,
        at: 2_500_000_000,
    })?;
    let before = receive(tools.preview(&project, false)?)?;
    let after = receive(tools.preview(&rolled, false)?)?;
    assert_eq!(before.len(), 90);
    assert_eq!(after.len(), 90);
    assert!(before[67][0] > 240 && before[67][2] < 20);
    assert!(after[67][2] > 240 && after[67][0] < 20);
    assert!(after[82][0] > 240 && after[82][2] < 20);
    let rendered = dir.path().join("rolled.mp4");
    tools.render(
        &rolled,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            ..Default::default()
        },
        &rendered,
    )?;
    let output = tools.probe(&rendered)?;
    assert!(output.duration.abs_diff(3_000_000_000) < 40_000_000);
    for (time, blue) in [("2.25", true), ("2.75", false)] {
        let frame = Process::new(tools.0.join("ffmpeg"))
            .args(["-v", "error", "-ss", time, "-i"])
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
        ensure!(
            frame.status.success() && frame.stdout.len() >= 3,
            "Cannot sample render"
        );
        assert!(frame.stdout[if blue { 2 } else { 0 }] > 240);
    }
    Ok(())
}

#[test]
#[ignore = "Requires installed FFmpeg tools and a software H.264 encoder"]
fn slipping_changes_preview_and_export_without_moving_the_clip() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("blue-then-red.mp4");
    ensure!(
        Process::new(tools.0.join("ffmpeg"))
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                "color=c=blue:s=320x180:r=30:d=1",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=320x180:r=30:d=1",
                "-filter_complex",
                "[0:v][1:v]concat=n=2:v=1:a=0[v]",
                "-map",
                "[v]",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
            ])
            .arg(&source)
            .status()?
            .success(),
        "Fixture failed"
    );
    let mut clip = tools.probe(&source)?;
    clip.end = 1_000_000_000;
    let project = Project::default().apply(Command::Append(clip))?;
    let slipped = project.apply(Command::Slip {
        index: 0,
        start: 900_000_000,
    })?;
    assert_eq!(project.clip_starts(), slipped.clip_starts());
    assert_eq!(project.duration(), slipped.duration());
    let saved = dir.path().join("slipped.ocproject");
    save(&slipped, &saved)?;
    assert_eq!(load(&saved)?, slipped);
    let original_frames = receive(tools.preview(&project, false)?)?;
    let slipped_frames = receive(tools.preview(&slipped, false)?)?;
    assert_eq!(original_frames.len(), 30);
    assert_eq!(slipped_frames.len(), 30);
    assert!(original_frames[15][2] > 240 && original_frames[15][0] < 20);
    assert!(slipped_frames[15][0] > 240 && slipped_frames[15][2] < 20);
    let rendered = dir.path().join("slipped.mp4");
    tools.render(
        &slipped,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            ..Default::default()
        },
        &rendered,
    )?;
    let encoded = tools.probe(&rendered)?;
    assert!(encoded.duration.abs_diff(1_000_000_000) < 40_000_000);
    let sample = Process::new(tools.0.join("ffmpeg"))
        .args(["-v", "error", "-ss", "0.5", "-i"])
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
    ensure!(
        sample.status.success() && sample.stdout.len() >= 3,
        "Cannot sample render"
    );
    assert!(sample.stdout[0] > 240 && sample.stdout[2] < 20);
    Ok(())
}

#[test]
#[ignore = "Requires installed FFmpeg tools and a software H.264 encoder"]
fn sliding_shifts_two_cuts_in_preview_and_export() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let mut clips = Vec::new();
    for (color, seconds) in [("blue", 3), ("yellow", 1), ("red", 2)] {
        let path = dir.path().join(format!("{color}.mp4"));
        ensure!(
            Process::new(tools.0.join("ffmpeg"))
                .args(["-v", "error", "-f", "lavfi", "-i"])
                .arg(format!("color=c={color}:s=320x180:r=30:d={seconds}"))
                .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
                .arg(&path)
                .status()?
                .success(),
            "Fixture failed"
        );
        clips.push(tools.probe(&path)?);
    }
    clips[0].end = 1_000_000_000;
    clips[1].end = 1_000_000_000;
    clips[2].start = 500_000_000;
    clips[2].end = 1_500_000_000;
    let project = Project::default()
        .apply(Command::Append(clips.remove(0)))?
        .apply(Command::Append(clips.remove(0)))?
        .apply(Command::Append(clips.remove(0)))?;
    let moved = project.apply(Command::Slide {
        left: 0,
        middle: 1,
        right: 2,
        start: 1_500_000_000,
    })?;
    assert_eq!(moved.clip_starts(), [0, 1_500_000_000, 2_500_000_000]);
    assert_eq!(moved.duration(), project.duration());
    let saved = dir.path().join("slid.ocproject");
    save(&moved, &saved)?;
    assert_eq!(load(&saved)?, moved);
    let before = receive(tools.preview(&project, false)?)?;
    let after = receive(tools.preview(&moved, false)?)?;
    assert_eq!(before.len(), 90);
    assert_eq!(after.len(), 90);
    assert!(before[37][0] > 230 && before[37][1] > 230);
    assert!(after[37][2] > 230 && after[37][0] < 20);
    assert!(before[67][0] > 230 && before[67][1] < 20);
    assert!(after[67][0] > 230 && after[67][1] > 230);

    let rendered = dir.path().join("slid.mp4");
    tools.render(
        &moved,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            ..Default::default()
        },
        &rendered,
    )?;
    assert!(tools.probe(&rendered)?.duration.abs_diff(3_000_000_000) < 40_000_000);
    for (time, channel) in [("1.25", 2), ("2.25", 1), ("2.75", 0)] {
        let sample = Process::new(tools.0.join("ffmpeg"))
            .args(["-v", "error", "-ss", time, "-i"])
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
        ensure!(
            sample.status.success() && sample.stdout.len() >= 3,
            "Cannot sample render"
        );
        assert!(sample.stdout[channel] > 230, "Unexpected color at {time}");
    }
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
            timeline_start: 0,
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
    let audio_project = Project::default()
        .apply(Command::Append(clip))?
        .apply(Command::Place {
            index: 0,
            track: 0,
            start: 500_000_000,
        })?;
    assert_eq!(audio_project.duration(), 1_500_000_000);
    let black = receive(tools.preview(&audio_project, true)?)?;
    assert_eq!(black.len(), 1);
    assert!(black[0].chunks_exact(3).all(|px| px.iter().all(|v| *v < 8)));
    let pcm = receive(tools.monitor(&audio_project, 0)?)?.concat();
    assert_eq!(pcm.len(), 72000 * 4);
    assert!(pcm[..48000 * 4 / 2].iter().all(|sample| *sample == 0));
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
    assert!(encoded.duration.abs_diff(1_500_000_000) < 40_000_000);
    Ok(())
}

#[test]
#[ignore = "Requires installed FFmpeg tools and software encoders"]
fn independent_video_lanes_composite_by_track_order() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let source = |name: &str, color: &str, duration: &str| -> Result<opencuts_core::Clip> {
        let path = dir.path().join(name);
        let status = Process::new(tools.0.join("ffmpeg"))
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg(format!("color=c={color}:s=320x180:r=30:d={duration}"))
            .args(["-an", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
            .arg(&path)
            .status()?;
        ensure!(status.success(), "Video fixture failed");
        tools.probe(&path)
    };
    let lower = source("lower-blue.mp4", "blue", "3")?;
    let upper = source("upper-red.mp4", "red", "1")?;
    let project = Project::default()
        .apply(Command::Append(lower))?
        .apply(Command::Append(upper))?
        .apply(Command::Place {
            index: 1,
            track: 1,
            start: 1_000_000_000,
        })?;
    assert_eq!(project.duration(), 3_000_000_000);
    let preview = receive(tools.preview(&project, true)?)?;
    assert_eq!(preview.len(), 1);
    assert!(
        preview[0][2] > preview[0][0],
        "V1 should show before V2 starts"
    );
    let overlap = project.interval(1_500_000_000, 1_600_000_000)?;
    let overlap_frame = receive(tools.preview(&overlap, true)?)?;
    assert!(
        overlap_frame[0][0] > overlap_frame[0][2],
        "V2 red should cover V1 blue during overlap"
    );
    let hidden = project.apply(Command::SetTrackState {
        track: 1,
        state: TrackState {
            locked: false,
            visible: false,
        },
    })?;
    let hidden_overlap = hidden.interval(1_500_000_000, 1_600_000_000)?;
    let hidden_frame = receive(tools.preview(&hidden_overlap, true)?)?;
    assert!(
        hidden_frame[0][2] > hidden_frame[0][0],
        "Hidden V2 must reveal V1 in preview"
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
    let lower_frame = sample("0.5")?;
    let upper_frame = sample("1.5")?;
    let tail_frame = sample("2.5")?;
    assert!(
        lower_frame[2] > lower_frame[0],
        "V1 must show before V2 starts"
    );
    assert!(
        upper_frame[0] > upper_frame[2],
        "V2 must be composited above V1"
    );
    assert!(
        tail_frame[2] > tail_frame[0],
        "V1 must resume after V2 ends"
    );
    let hidden_render = dir.path().join("hidden-v2.mp4");
    tools.render(
        &hidden,
        &opencuts_media::Settings {
            width: 320,
            height: 180,
            ..Default::default()
        },
        &hidden_render,
    )?;
    let hidden_sample = Process::new(tools.0.join("ffmpeg"))
        .args(["-v", "error", "-ss", "1.5", "-i"])
        .arg(&hidden_render)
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
    ensure!(
        hidden_sample.status.success() && hidden_sample.stdout.len() >= 3,
        "Cannot sample hidden render"
    );
    assert!(
        hidden_sample.stdout[2] > hidden_sample.stdout[0],
        "Hidden V2 must reveal V1 in export"
    );
    Ok(())
}

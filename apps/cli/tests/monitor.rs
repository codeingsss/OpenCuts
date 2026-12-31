use anyhow::{Result, ensure};
use opencuts_core::{AudioEdit, AudioTrackState, Command, Project};
use opencuts_media::{
    Tools,
    preview::{Pipe, SIZE, timestamp},
};
use std::{process::Command as Process, sync::mpsc::RecvTimeoutError, time::Duration};

fn receive(pipe: Pipe) -> Result<Vec<Vec<u8>>> {
    let mut chunks = Vec::new();
    loop {
        match pipe.blocks.recv_timeout(Duration::from_secs(5)) {
            Ok(frame) => chunks.push(frame?),
            Err(RecvTimeoutError::Disconnected) => return Ok(chunks),
            Err(e) => return Err(e.into()),
        }
    }
}
#[test]
fn monitor_clock() {
    assert_eq!(timestamp(30), 1_000_000_000);
    assert_eq!(timestamp(1_080_000), 36_000_000_000_000);
}

#[test]
#[ignore = "Requires installed FFmpeg tools"]
fn monitor_mix_combines_streams_and_obeys_bus_controls() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let source = dir.path().join("two-tones.mkv");
    let created = Process::new(tools.0.join("ffmpeg"))
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=440:sample_rate=48000:duration=1",
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=660:sample_rate=48000:duration=1",
            "-map",
            "0:a",
            "-map",
            "1:a",
            "-c:a",
            "pcm_s16le",
        ])
        .arg(&source)
        .status()?;
    ensure!(created.success(), "Cannot create two-tone fixture");
    let clip = tools.probe(&source)?;
    assert_eq!(clip.audio.len(), 2);
    let project = Project::default().apply(Command::Append(clip))?;
    let first = receive(tools.monitor(&project, 0)?)?.concat();
    let second = receive(tools.monitor(&project, 1)?)?.concat();
    let mixed = receive(tools.monitor_mix(&project)?)?.concat();
    assert_eq!(first.len(), 48_000 * 4);
    assert_eq!(second.len(), first.len());
    assert_eq!(mixed.len(), first.len());
    let samples = |pcm: &[u8]| {
        pcm.chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
            .collect::<Vec<_>>()
    };
    let a = samples(&first);
    let b = samples(&second);
    let sum = samples(&mixed);
    let max_error = a
        .iter()
        .zip(&b)
        .zip(&sum)
        .map(|((a, b), actual)| (i32::from(*a) + i32::from(*b) - i32::from(*actual)).abs())
        .max()
        .unwrap_or_default();
    assert!(
        max_error <= 20,
        "Monitor mix differs by {max_error} PCM units"
    );
    let muted = project.apply(Command::SetAudioTrackState {
        track: 0,
        state: AudioTrackState {
            mute: true,
            solo: false,
        },
    })?;
    assert_eq!(receive(tools.monitor_mix(&muted)?)?.concat(), second);
    let solo = project.apply(Command::SetAudioTrackState {
        track: 0,
        state: AudioTrackState {
            mute: false,
            solo: true,
        },
    })?;
    assert_eq!(receive(tools.monitor_mix(&solo)?)?.concat(), first);
    Ok(())
}
#[test]
#[ignore = "Uses private FFmpeg installation"]
fn two_cuts() -> Result<()> {
    let tools = Tools::discover()?;
    let dir = tempfile::tempdir()?;
    let mut p = Project::default();
    for color in ["red", "blue"] {
        let path = dir.path().join(format!("{color}.mkv"));
        let result = Process::new(tools.0.join("ffmpeg"))
            .args([
                "-v",
                "error",
                "-f",
                "lavfi",
                "-i",
                &format!("color={color}:s=320x180:r=30:d=1"),
                "-f",
                "lavfi",
                "-i",
                "anullsrc=r=48000:d=1",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=1",
                "-map",
                "0:v",
                "-map",
                "1:a",
                "-map",
                "2:a",
                "-metadata:s:a:1",
                "title=Mic",
                "-c:v",
                "libx264",
                "-c:a",
                "pcm_s16le",
            ])
            .arg(&path)
            .status()?;
        ensure!(result.success(), "Sample creation failed");
        let mut c = tools.probe(&path)?;
        assert_eq!(c.audio.len(), 2);
        c.start = 200_000_000;
        c.end = 700_000_000;
        p = p.apply(Command::Append(c))?;
    }
    let images = receive(tools.preview(&p, false)?)?;
    assert_eq!(images.len(), 30);
    for (i, frame) in images.iter().enumerate() {
        assert_eq!(frame.len(), SIZE[0] * SIZE[1] * 3);
        assert!(
            frame[if i < 15 { 0 } else { 2 }] > 240,
            "Wrong color at {i}"
        );
    }
    let samples = receive(tools.monitor(&p, 0)?)?;
    assert_eq!(samples.iter().map(Vec::len).sum::<usize>(), 48000 * 4);
    assert!(samples.iter().flatten().all(|v| *v == 0));
    let peaks = tools.peaks_for(&p.clips[0], 1)?;
    assert_eq!(peaks.len(), 2048);
    assert!(peaks.iter().any(|peak| *peak > 0.001));
    let isolated = receive(tools.monitor(&p, 1)?)?.concat();
    assert_eq!(isolated.len(), 48000 * 4);
    assert!(isolated.iter().any(|sample| *sample != 0));
    let first_muted = p.apply(Command::AudioAdjust {
        index: 0,
        track: 1,
        value: AudioEdit {
            mute: true,
            ..Default::default()
        },
    })?;
    let first_muted_pcm = receive(tools.monitor(&first_muted, 1)?)?.concat();
    let shifted_only = Project::default()
        .apply(Command::Append(p.clips[1].clone()))?
        .apply(Command::Place {
            index: 0,
            track: 0,
            start: 500_000_000,
        })?;
    let shifted_pcm = receive(tools.monitor(&shifted_only, 1)?)?.concat();
    assert!(
        shifted_pcm[..48_000 * 2].iter().all(|sample| *sample == 0),
        "shifted first nonzero byte at {}",
        shifted_pcm
            .iter()
            .position(|sample| *sample != 0)
            .unwrap_or(usize::MAX)
    );
    assert!(
        first_muted_pcm[..48_000 * 2]
            .iter()
            .all(|sample| *sample == 0),
        "first nonzero byte at {}",
        first_muted_pcm
            .iter()
            .position(|sample| *sample != 0)
            .unwrap_or(usize::MAX)
    );
    let bus_muted = p.apply(Command::SetAudioTrackState {
        track: 1,
        state: AudioTrackState {
            mute: true,
            solo: false,
        },
    })?;
    let silent_pcm = receive(tools.monitor(&bus_muted, 1)?)?.concat();
    assert_eq!(silent_pcm.len(), isolated.len());
    assert!(silent_pcm.iter().all(|sample| *sample == 0));
    let bus_solo = p.apply(Command::SetAudioTrackState {
        track: 0,
        state: AudioTrackState {
            mute: false,
            solo: true,
        },
    })?;
    let other_silent = receive(tools.monitor(&bus_solo, 1)?)?.concat();
    assert!(other_silent.iter().all(|sample| *sample == 0));
    let bus_wav = dir.path().join("bus-muted.wav");
    tools.render(
        &bus_muted,
        &opencuts_media::Settings {
            tracks: vec![1],
            ..Default::default()
        },
        &bus_wav,
    )?;
    let bus_pcm = Process::new(tools.0.join("ffmpeg"))
        .args(["-v", "error", "-i"])
        .arg(&bus_wav)
        .args(["-f", "s16le", "-ac", "2", "-ar", "48000", "pipe:1"])
        .output()?;
    ensure!(bus_pcm.status.success(), "Cannot decode bus-mute export");
    assert_eq!(bus_pcm.stdout.len(), isolated.len());
    assert!(bus_pcm.stdout.iter().all(|sample| *sample == 0));
    let louder = p.apply(Command::AudioAdjust {
        index: 0,
        track: 1,
        value: AudioEdit {
            gain_db: 6,
            mute: false,
            pan: 0,
        },
    })?;
    let louder_pcm = receive(tools.monitor(&louder, 1)?)?.concat();
    let one_base = receive(tools.monitor(&p.interval(0, 500_000_000)?, 1)?)?.concat();
    let one_loud = receive(tools.monitor(&louder.interval(0, 500_000_000)?, 1)?)?.concat();
    let peak = |pcm: &[u8]| {
        pcm.chunks_exact(2)
            .map(|pair| i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs())
            .max()
            .unwrap_or_default()
    };
    assert_eq!(louder_pcm.len(), isolated.len());
    assert!(peak(&one_loud) as f32 > peak(&one_base) as f32 * 1.8);
    let panned = p.apply(Command::AudioAdjust {
        index: 0,
        track: 1,
        value: AudioEdit {
            pan: 100,
            ..Default::default()
        },
    })?;
    let panned_pcm = receive(tools.monitor(&panned, 1)?)?.concat();
    let channel_peak = |pcm: &[u8], channel: usize| {
        pcm.chunks_exact(4)
            .take(24_000)
            .map(|frame| {
                i16::from_le_bytes([frame[channel * 2], frame[channel * 2 + 1]]).unsigned_abs()
            })
            .max()
            .unwrap_or_default()
    };
    let left = channel_peak(&panned_pcm, 0);
    let right = channel_peak(&panned_pcm, 1);
    assert!(
        right > 0 && (left as f32) < right as f32 * 0.1,
        "pan peaks: left {left}, right {right}"
    );
    let pan_wav = dir.path().join("isolated-pan.wav");
    tools.render(
        &panned,
        &opencuts_media::Settings {
            tracks: vec![1],
            ..Default::default()
        },
        &pan_wav,
    )?;
    let pan_output = Process::new(tools.0.join("ffmpeg"))
        .args(["-v", "error", "-i"])
        .arg(&pan_wav)
        .args(["-f", "s16le", "-ac", "2", "-ar", "48000", "pipe:1"])
        .output()?;
    ensure!(
        pan_output.status.success(),
        "Cannot decode panned audio export"
    );
    assert_eq!(pan_output.stdout.len(), 48000 * 4);
    assert!(channel_peak(&pan_output.stdout, 1) > 0);
    assert!(
        (channel_peak(&pan_output.stdout, 0) as f32)
            < channel_peak(&pan_output.stdout, 1) as f32 * 0.1
    );
    let muted = p.apply(Command::AudioAdjust {
        index: 0,
        track: 1,
        value: AudioEdit {
            gain_db: 0,
            mute: true,
            pan: 0,
        },
    })?;
    let mixed = receive(tools.monitor(&muted, 1)?)?.concat();
    assert_eq!(mixed.len(), 48000 * 4);
    assert!(mixed[..48_000].iter().all(|sample| *sample == 0));
    assert!(mixed[48_000..].iter().any(|sample| *sample != 0));
    let wav = dir.path().join("isolated-mute.wav");
    tools.render(
        &muted,
        &opencuts_media::Settings {
            tracks: vec![1],
            ..Default::default()
        },
        &wav,
    )?;
    let decoded = Process::new(tools.0.join("ffmpeg"))
        .args(["-v", "error", "-i"])
        .arg(&wav)
        .args(["-f", "s16le", "-ac", "2", "-ar", "48000", "pipe:1"])
        .output()?;
    ensure!(
        decoded.status.success(),
        "Cannot decode isolated audio export"
    );
    assert_eq!(decoded.stdout.len(), 48000 * 4);
    assert!(decoded.stdout[..48_000].iter().all(|sample| *sample == 0));
    assert!(decoded.stdout[48_000..].iter().any(|sample| *sample != 0));
    let after = p.interval(500_000_000, p.duration())?;
    let still = receive(tools.preview(&after, true)?)?;
    assert_eq!(still.len(), 1);
    assert!(still[0][2] > 240);
    let src = &p.clips[0];
    let thumb = tools.thumbnail(src)?;
    assert_eq!(thumb.len(), 192 * 108 * 3);
    assert!(thumb[0] > 240);
    let peaks = tools.peaks(src)?;
    assert_eq!(peaks.len(), 2048);
    assert!(peaks.iter().all(|p| *p == 0.));
    let transformed = p.apply(Command::Adjust {
        index: 0,
        value: opencuts_core::Adjust {
            scale: 50,
            x: 20,
            rotation: 30,
            flip: true,
            gain_db: -8,
            ..Default::default()
        },
    })?;
    let altered = receive(tools.preview(&transformed, true)?)?;
    let sample = |rgb: &[u8], x: usize, y: usize| rgb[(SIZE[0] * y + x) * 3];
    assert!(sample(&altered[0], 5, 5) < 10);
    assert!(sample(&altered[0], 448, 180) > 240);
    let dest = dir.path().join("adjusted.mp4");
    tools.render(
        &transformed,
        &opencuts_media::Settings {
            width: 640,
            height: 360,
            ..Default::default()
        },
        &dest,
    )?;
    let decoded = Process::new(tools.0.join("ffmpeg"))
        .args(["-v", "error", "-i"])
        .arg(&dest)
        .args([
            "-frames:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()?;
    assert!(decoded.status.success());
    assert!(sample(&decoded.stdout, 5, 5) < 10);
    assert!(sample(&decoded.stdout, 448, 180) > 235);
    Ok(())
}

//! External codec discovery and playback.
use anyhow::{Context, Result, ensure};
use opencuts_core::{Clip, MediaKind};
use serde_json::Value;
use std::{
    path::{Path, PathBuf},
    process::{Child, Command, Output},
};

/// Directory containing ffmpeg, ffplay and ffprobe.
pub struct Tools(pub PathBuf);
fn checked(out: Output) -> Result<Vec<u8>> {
    ensure!(
        out.status.success(),
        "{}: {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    );
    Ok(out.stdout)
}
impl Tools {
    /// Explicit offline override or private Windows installation.
    pub fn discover() -> Result<Self> {
        if let Some(dir) = std::env::var_os("OPENCUTS_BIN") {
            let dir = PathBuf::from(dir)
                .canonicalize()
                .context("Invalid OPENCUTS_BIN folder")?;
            ensure!(dir.is_dir(), "OPENCUTS_BIN must be a folder");
            return Ok(Self(dir));
        }
        #[cfg(windows)]
        {
            let dir =
                PathBuf::from(std::env::var_os("LOCALAPPDATA").context("Missing LOCALAPPDATA")?)
                    .join("OpenCuts/ffmpeg-9.1-essentials_build/bin");
            if !dir.is_dir() {
                checked(
                    Command::new("powershell.exe")
                        .args([
                            "-NoProfile",
                            "-NonInteractive",
                            "-Command",
                            include_str!("../../../tools/codecs.ps1"),
                        ])
                        .output()?,
                )?;
            }
            Ok(Self(dir))
        }
        #[cfg(not(windows))]
        Ok(Self(PathBuf::new()))
    }
    fn tool(&self, name: &str) -> Command {
        let mut command = Command::new(self.0.join(name));
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        command
    }
    /// Inspect a local video, audio file, or still image and retain audio stream names.
    /// Still images receive a five-second default duration; users can trim them on the timeline.
    pub fn probe(&self, path: &Path) -> Result<Clip> {
        let path = path.canonicalize()?;
        ensure!(path.is_file(), "Expected a local file");
        let data = checked(
            self.tool("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-protocol_whitelist",
                    "file",
                    "-show_streams",
                    "-show_format",
                    "-of",
                    "json",
                ])
                .arg(&path)
                .output()?,
        )?;
        let json: Value = serde_json::from_slice(&data)?;
        let streams = json["streams"].as_array().context("Missing streams")?;
        let video = streams
            .iter()
            .find(|s| s["codec_type"] == "video" && s["disposition"]["attached_pic"] != 1);
        let audio = streams
            .iter()
            .filter(|s| s["codec_type"] == "audio")
            .enumerate()
            .map(|(i, s)| {
                s["tags"]["title"]
                    .as_str()
                    .filter(|v| !v.is_empty())
                    .map(str::to_owned)
                    .unwrap_or_else(|| format!("Audio {}", i + 1))
            })
            .collect::<Vec<_>>();
        let ext = path
            .extension()
            .and_then(|v| v.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        let still =
            ["bmp", "jpg", "jpeg", "png", "tif", "tiff", "webp", "avif"].contains(&ext.as_str());
        let kind = if video.is_some() && still {
            MediaKind::Image
        } else if video.is_some() {
            MediaKind::Video
        } else {
            ensure!(!audio.is_empty(), "No audio or video stream");
            MediaKind::Audio
        };
        let duration = if kind == MediaKind::Image {
            5.0
        } else {
            json["format"]["duration"]
                .as_str()
                .and_then(|v| v.parse::<f64>().ok())
                .or_else(|| {
                    streams
                        .iter()
                        .filter(|stream| {
                            stream["codec_type"] == "audio" || stream["codec_type"] == "video"
                        })
                        .filter_map(|stream| stream["duration"].as_str()?.parse::<f64>().ok())
                        .max_by(f64::total_cmp)
                })
                .context("Unknown duration")?
        };
        ensure!(
            duration.is_finite() && duration > 0. && duration < u64::MAX as f64 / 1e9,
            "Invalid duration"
        );
        let end = (duration * 1e9).round() as u64;
        let codec = video
            .and_then(|stream| stream["codec_name"].as_str())
            .or_else(|| {
                streams
                    .iter()
                    .find(|stream| stream["codec_type"] == "audio")
                    .and_then(|stream| stream["codec_name"].as_str())
            })
            .context("Unknown media codec")?;
        Ok(Clip {
            timeline_start: None,
            track: 0,
            kind,
            adjust: Default::default(),
            path,
            start: 0,
            end,
            duration: end,
            codec: codec.into(),
            audio,
            audio_edits: vec![],
        })
    }
    /// List compiled capabilities. Hardware availability requires a real encode.
    pub fn codecs(&self) -> Result<String> {
        let mut report = String::new();
        for option in ["-decoders", "-encoders"] {
            report.push_str(&String::from_utf8(checked(
                self.tool("ffmpeg")
                    .args(["-hide_banner", option])
                    .output()?,
            )?)?);
        }
        Ok(report)
    }
    /// Start a separate player for a selected interval.
    pub fn play(&self, c: &Clip) -> Result<Child> {
        ensure!(
            c.path.is_file() && c.start < c.end,
            "Missing source or invalid range"
        );
        let mut command = self.tool("ffplay");
        if c.kind == MediaKind::Image {
            command.args(["-loop", "1", "-framerate", "30"]);
        }
        let seek = if c.kind == MediaKind::Image {
            "0".to_owned()
        } else {
            format!("{:.9}", c.start as f64 / 1e9)
        };
        Ok(command
            .args([
                "-autoexit",
                "-loglevel",
                "error",
                "-protocol_whitelist",
                "file",
                "-ss",
                &seek,
                "-t",
                &format!("{:.9}", (c.end - c.start) as f64 / 1e9),
                "-i",
            ])
            .arg(&c.path)
            .spawn()?)
    }
}
pub mod assets;
mod export;
pub mod preview;
mod settings;
pub use settings::{FORMATS, Settings};

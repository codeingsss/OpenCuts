use super::*;
use serde::{Deserialize, Serialize};

/// Output parameters. Rates are kbit/s, sample rate in Hz, audio indices zero based.
/// Empty tracks omit audio. Multiple indices create independent output streams.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub width: u32,
    pub height: u32,
    pub fps: String,
    pub encoder: String,
    pub pixel: String,
    pub mode: String,
    pub bitrate: u32,
    pub quality: u8,
    pub color: String,
    pub input_color: String,
    pub sample_rate: u32,
    pub audio_kbps: u32,
    pub tracks: Vec<usize>,
    /// Burn project captions into video frames. Has no effect on audio-only output.
    pub burn_captions: bool,
    /// Optional half-open timeline interval in nanoseconds.
    pub interval: Option<[u64; 2]>,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            fps: "30".into(),
            encoder: "libx264".into(),
            pixel: "yuv420p".into(),
            mode: "Auto".into(),
            bitrate: 8000,
            quality: 20,
            color: "Source".into(),
            input_color: "Auto".into(),
            sample_rate: 48000,
            audio_kbps: 192,
            tracks: vec![0],
            burn_captions: true,
            interval: None,
        }
    }
}

/// Supported output containers, including audio-only formats.
pub const FORMATS: &[&str] = &["mp4", "mov", "mkv", "webm", "gif", "wav", "flac", "mp3"];

impl Settings {
    /// Return compatible video candidates. Device initialization is checked separately.
    pub fn candidates(format: &str) -> &'static [&'static str] {
        match format {
            "webm" => &["libvpx-vp9", "libaom-av1", "libsvtav1"],
            "gif" => &["gif"],
            "wav" | "flac" | "mp3" => &[],
            "mov" => &[
                "libx264",
                "libx265",
                "prores_ks",
                "png",
                "qtrle",
                "h264_nvenc",
                "hevc_nvenc",
            ],
            _ => &[
                "libx264",
                "libx265",
                "mpeg4",
                "libaom-av1",
                "libsvtav1",
                "libvpx-vp9",
                "h264_nvenc",
                "hevc_nvenc",
                "av1_nvenc",
                "h264_qsv",
                "hevc_qsv",
                "av1_qsv",
                "h264_amf",
                "hevc_amf",
                "av1_amf",
                "h264_videotoolbox",
                "hevc_videotoolbox",
            ],
        }
    }
    /// Validate filter inputs before constructing FFmpeg arguments.
    pub fn validate(&self, format: &str) -> Result<()> {
        ensure!(
            FORMATS.contains(&format),
            "Choose MP4, MOV, MKV, WebM, GIF, WAV, FLAC or MP3"
        );
        let candidates = Self::candidates(format);
        if !candidates.is_empty() {
            ensure!(
                candidates.contains(&self.encoder.as_str()),
                "Invalid {format} encoder. Choose {candidates:?}"
            );
            ensure!(
                self.width > 0 && self.height > 0,
                "Width and height must be positive"
            );
            let (n, d) = self.fps.split_once('/').unwrap_or((&self.fps, "1"));
            ensure!(
                n.parse::<i32>()? > 0
                    && d.parse::<i32>()? > 0
                    && !n.starts_with('+')
                    && !d.starts_with('+'),
                "Use positive FPS such as 60 or 30000/1001"
            );
            ensure!(
                !self.pixel.is_empty()
                    && self
                        .pixel
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_'),
                "Choose a pixel format from the encoder list"
            );
            if self.pixel.contains("420") || matches!(self.pixel.as_str(), "nv12" | "p010le") {
                ensure!(
                    self.width.is_multiple_of(2) && self.height.is_multiple_of(2),
                    "4:2:0 requires even dimensions. Try 4:4:4 or round up"
                );
            }
            ensure!(
                matches!(
                    self.color.as_str(),
                    "Source" | "BT.709" | "BT.2020 PQ" | "BT.2020 HLG"
                ),
                "Unknown color space"
            );
            ensure!(
                matches!(
                    self.input_color.as_str(),
                    "Auto" | "BT.709" | "BT.2020 PQ" | "BT.2020 HLG"
                ),
                "Unknown input color"
            );
            match self.mode.as_str() {
                "Auto" => (),
                "CQ" => ensure!(
                    matches!(
                        self.encoder.as_str(),
                        "libx264" | "libx265" | "libaom-av1" | "libsvtav1" | "libvpx-vp9"
                    ) && self.quality
                        <= if self.encoder.starts_with("libx") {
                            51
                        } else {
                            63
                        },
                    "Try software encoding with CQ 0 to 51"
                ),
                "CBR" => ensure!(
                    matches!(self.encoder.as_str(), "libx264" | "libx265") && self.bitrate > 0,
                    "CBR requires libx264 or libx265 and a positive bitrate"
                ),
                "VBR" => ensure!(
                    self.bitrate > 0
                        && !matches!(self.encoder.as_str(), "gif" | "png" | "qtrle" | "prores_ks"),
                    "Choose Auto or a positive video bitrate"
                ),
                _ => anyhow::bail!("Select Auto, CBR, VBR or CQ"),
            }
        }
        if format != "gif" {
            ensure!(
                self.sample_rate > 0 && self.audio_kbps > 0,
                "Use a positive sample rate and bitrate"
            );
            ensure!(
                !candidates.is_empty() || !self.tracks.is_empty(),
                "Select an audio track"
            );
            ensure!(
                !matches!(format, "wav" | "mp3" | "flac") || self.tracks.len() == 1,
                "Choose one track or use MKV for multiple tracks"
            );
            let mut seen = std::collections::HashSet::new();
            ensure!(
                self.tracks.iter().all(|i| seen.insert(i)),
                "Duplicate audio index"
            );
        }
        Ok(())
    }
    pub(crate) fn video_args(&self, cmd: &mut Command) {
        cmd.args(["-c:v", &self.encoder, "-pix_fmt", &self.pixel]);
        let mut x265_params = Vec::new();
        let tags = match self.color.as_str() {
            "BT.709" => Some(("bt709", "bt709", "bt709")),
            "BT.2020 PQ" => Some(("bt2020nc", "smpte2084", "bt2020")),
            "BT.2020 HLG" => Some(("bt2020nc", "arib-std-b67", "bt2020")),
            _ => None,
        };
        if let Some((matrix, transfer, primaries)) = tags {
            cmd.args([
                "-colorspace",
                matrix,
                "-color_trc",
                transfer,
                "-color_primaries",
                primaries,
            ]);
            if self.encoder == "libx265" {
                x265_params.push(format!(
                    "colorprim={primaries}:transfer={transfer}:colormatrix={matrix}"
                ));
            }
        }
        let rate = format!("{}k", self.bitrate);
        match self.mode.as_str() {
            "CQ" => {
                cmd.args(["-crf", &self.quality.to_string()]);
                if matches!(self.encoder.as_str(), "libaom-av1" | "libvpx-vp9") {
                    cmd.args(["-b:v", "0"]);
                }
            }
            "VBR" => {
                cmd.args(["-b:v", &rate]);
            }
            "CBR" => {
                cmd.args([
                    "-b:v",
                    &rate,
                    "-minrate",
                    &rate,
                    "-maxrate",
                    &rate,
                    "-bufsize",
                    &format!("{}k", u64::from(self.bitrate) * 2),
                ]);
                if self.encoder == "libx264" {
                    cmd.args(["-x264-params", "nal-hrd=cbr"]);
                } else if self.encoder == "libx265" {
                    x265_params.push("strict-cbr=1".into());
                }
            }
            _ => (),
        }
        if !x265_params.is_empty() {
            cmd.args(["-x265-params", &x265_params.join(":")]);
        }
    }
}

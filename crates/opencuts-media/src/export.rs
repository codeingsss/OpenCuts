use super::*;
use opencuts_core::{MediaKind, Project};
use tempfile::{NamedTempFile, TempDir};

pub(crate) struct Sequence {
    pub(crate) command: Command,
    // Keep the generated SubRip file alive until FFmpeg finishes reading it.
    pub(crate) _subtitle_dir: Option<TempDir>,
}

/// Apply clip geometry after fitting the source to the output canvas.
fn geometry(a: opencuts_core::Adjust, w: u32, h: u32) -> String {
    let mut chain = String::new();
    if a.flip {
        chain.push_str(",hflip");
    }
    if a.rotation != 0 {
        chain.push_str(&format!(
            ",rotate={}*PI/180:ow=rotw({}*PI/180):oh=roth({}*PI/180):c=black@0",
            a.rotation, a.rotation, a.rotation
        ));
    }
    let dx = i64::from(w) * i64::from(a.x) / 100;
    let dy = i64::from(h) * i64::from(a.y) / 100;
    if a.scale != 100 {
        chain.push_str(&format!(
            ",scale='max(2,trunc(iw*{}/200)*2)':'max(2,trunc(ih*{}/200)*2)'",
            a.scale, a.scale
        ));
    }
    if a.rotation != 0 || a.scale != 100 || dx != 0 || dy != 0 {
        chain.push_str(&format!(",pad='max(iw,{w})+{}':'max(ih,{h})+{}':(ow-iw)/2+{dx}:(oh-ih)/2+{dy}:black@0,crop={w}:{h}:(iw-ow)/2:(ih-oh)/2",dx.abs()*2,dy.abs()*2));
    }
    chain
}
fn color_filter(s: &Settings) -> String {
    if s.color == "Source" {
        return String::new();
    }
    let params = |color: &str, suffix: &str| {
        let (matrix, transfer, primaries) = match color {
            "BT.2020 PQ" => ("bt2020nc", "smpte2084", "bt2020"),
            "BT.2020 HLG" => ("bt2020nc", "arib-std-b67", "bt2020"),
            _ => ("bt709", "bt709", "bt709"),
        };
        format!("matrix{suffix}={matrix}:transfer{suffix}={transfer}:primaries{suffix}={primaries}")
    };
    let mut filter = format!("zscale={}", params(&s.color, ""));
    if s.input_color != "Auto" {
        filter.push(':');
        filter.push_str(&params(&s.input_color, "in"));
    }
    format!("{filter},")
}

/// Describe compiled encoders. Hardware support is verified at render time.
impl Tools {
    /// Report video encoders compiled into this FFmpeg installation.
    pub fn encoders(&self) -> Result<Vec<String>> {
        let list = String::from_utf8(checked(
            self.tool("ffmpeg")
                .args(["-hide_banner", "-encoders"])
                .output()?,
        )?)?;
        Ok(list
            .lines()
            .filter_map(|l| {
                let mut cols = l.split_whitespace();
                cols.next()?
                    .starts_with('V')
                    .then(|| cols.next().map(String::from))
                    .flatten()
            })
            .collect())
    }
    /// Check actual device initialization for this frame size, rate and format.
    /// A successful one-frame encode does not reserve the device.
    fn test_device(&self, s: &Settings) -> Result<()> {
        let mut probe = self.tool("ffmpeg");
        probe.args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            &format!(
                "color=size={}x{}:rate={},format={}",
                s.width, s.height, s.fps, s.pixel
            ),
            "-frames:v",
            "1",
        ]);
        s.video_args(&mut probe);
        checked(probe.args(["-f","null","-"]).output()?).with_context(||
        format!("{} failed its device check at {}x{} {} fps. Try libx264, Auto and yuv420p or change the driver / dimensions",s.encoder,s.width,s.height,s.fps))?;
        Ok(())
    }
    pub(crate) fn sequence(
        &self,
        p: &Project,
        s: &Settings,
        video: bool,
        audio: &[usize],
        monitor_mix: bool,
    ) -> Result<Sequence> {
        ensure!(
            !monitor_mix || !audio.is_empty(),
            "Monitor mix needs audio tracks"
        );
        let mut cmd = self.tool("ffmpeg");
        cmd.args(["-v", "error", "-nostdin"]);
        let mut graph = String::new();
        let mut audio_labels = vec![vec![String::new(); p.clips.len()]; audio.len()];
        let convert = color_filter(s);
        let (w, h) = (s.width, s.height);
        let starts = p.clip_starts();
        let samples =
            |ns: u64| (u128::from(ns) * u128::from(s.sample_rate)).div_ceil(1_000_000_000);
        let total_samples = samples(p.duration());
        for (i, c) in p.clips.iter().enumerate() {
            ensure!(c.path.is_file(), "Missing media: {}", c.path.display());
            let len = format!("{:.9}", (c.end - c.start) as f64 / 1e9);
            let start = starts[i];
            let start_seconds = format!("{:.9}", start as f64 / 1e9);
            if c.kind == MediaKind::Image {
                cmd.args(["-loop", "1", "-framerate", &s.fps]);
            }
            let seek = if c.kind == MediaKind::Image {
                "0".to_owned()
            } else {
                format!("{:.9}", c.start as f64 / 1e9)
            };
            cmd.args([
                "-protocol_whitelist",
                "file",
                "-ss",
                &seek,
                "-t",
                &len,
                "-i",
            ])
            .arg(&c.path);
            if video && p.track_visible(c.track) {
                if c.kind == MediaKind::Audio {
                    graph.push_str(&format!(
                        "color=c=black@0:s={w}x{h}:r={}:d={len},format=rgba,setsar=1,setpts=PTS-STARTPTS+{start_seconds}/TB[v{i}];",
                        s.fps
                    ));
                } else {
                    let transform = geometry(c.adjust, w, h);
                    graph.push_str(&format!("[{i}:V:0]setpts=PTS-STARTPTS,{convert}format=rgba,scale={w}:{h}:force_original_aspect_ratio=decrease:reset_sar=1,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black@0,setsar=1{transform},setsar=1,tpad=stop_mode=clone:stop_duration={len},trim=duration={len},setpts=PTS-STARTPTS+{start_seconds}/TB[v{i}];"));
                }
            }
            for (slot, track) in audio.iter().enumerate() {
                let hz = s.sample_rate;
                let delay = samples(start);
                let clip_samples = samples(c.end - c.start);
                let label = format!("a{i}_{slot}");
                audio_labels[slot][i] = label.clone();
                if *track >= c.audio.len() {
                    graph.push_str(&format!("anullsrc=r={hz}:cl=stereo,atrim=end_sample={total_samples},asetpts=PTS-STARTPTS[{label}];"));
                } else {
                    let edit = c.audio_edits.get(*track).copied().unwrap_or_default();
                    let gain_db = c.adjust.gain_db.saturating_add(edit.gain_db).clamp(-90, 24);
                    let gain = if c.adjust.mute || edit.mute || p.audio_track_muted(*track) {
                        "volume=0,".into()
                    } else if gain_db != 0 {
                        format!("volume={gain_db}dB,")
                    } else {
                        String::new()
                    };
                    let pan = if edit.pan == 0 {
                        String::new()
                    } else {
                        let position = edit.pan as f32 / 100.;
                        let left = (1. - position).min(1.);
                        let right = (1. + position).min(1.);
                        format!("pan=stereo|c0={left:.3}*c0|c1={right:.3}*c1,")
                    };
                    graph.push_str(&format!("[{i}:a:{track}]asetpts=PTS-STARTPTS,{gain}aresample={hz}:async=1:first_pts=0,aformat=channel_layouts=stereo,{pan}apad,atrim=end_sample={clip_samples},asetpts=PTS-STARTPTS,adelay={delay}S:all=1,apad,atrim=end_sample={total_samples}[{label}];"));
                }
            }
        }
        for track in audio {
            ensure!(
                p.clips.iter().any(|c| c.audio.len() > *track)
                    || (*track == 0 && p.clips.iter().all(|c| c.audio.is_empty())),
                "Audio index {track} unavailable. Choose an existing stream or disable audio"
            );
        }
        if video {
            let tracks = p.track_count();
            let total = p.duration() as f64 / 1e9;
            for track in 0..tracks {
                let clips: Vec<_> = p
                    .clips
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| usize::from(c.track) == track && p.track_visible(c.track))
                    .map(|(i, _)| i)
                    .collect();
                if clips.is_empty() {
                    graph.push_str(&format!(
                        "color=c=black@0:s={w}x{h}:r={}:d={total:.9},format=rgba[vtrack{track}];",
                        s.fps
                    ));
                    continue;
                }
                let mut base = format!("vtrackbase{track}");
                graph.push_str(&format!(
                    "color=c=black@0:s={w}x{h}:r={}:d={total:.9},format=rgba[{base}];",
                    s.fps
                ));
                for (slot, index) in clips.iter().enumerate() {
                    let next = format!("vtrack{track}_{slot}");
                    graph.push_str(&format!("[{base}][v{index}]overlay=shortest=0:eof_action=pass:repeatlast=0:format=auto[{next}];"));
                    base = next;
                }
                graph.push_str(&format!("[{base}]null[vtrack{track}];"));
            }
            graph.push_str(&format!(
                "color=c=black@0:s={w}x{h}:r={}:d={total:.9},format=rgba[vbase];",
                s.fps
            ));
            let mut base = "vbase".to_owned();
            for track in 0..tracks {
                let next = format!("vcomp{track}");
                graph.push_str(&format!(
                    "[{base}][vtrack{track}]overlay=shortest=0:eof_action=pass:format=auto[{next}];"
                ));
                base = next;
            }
            if s.burn_captions && !p.captions.is_empty() {
                graph.push_str(&format!("[{base}]subtitles=filename=captions.srt[vsub];"));
                base = "vsub".to_owned();
            }
            graph.push_str(&format!("[{base}]fps={},format={}[video]", s.fps, s.pixel));
        }
        if graph.ends_with(';') {
            graph.pop();
        }
        for (j, labels) in audio_labels.iter().enumerate() {
            let total = p.duration() as f64 / 1e9;
            graph.push_str(&format!(
                ";anullsrc=r={}:cl=stereo:d={total:.9}[abase{j}]",
                s.sample_rate
            ));
            let inputs = labels
                .iter()
                .map(|label| format!("[{label}]"))
                .collect::<String>();
            graph.push_str(&format!(";[abase{j}]{inputs}amix=inputs={}:duration=longest:normalize=0,atrim=end_sample={total_samples},asetpts=PTS-STARTPTS[out{j}]",labels.len()+1));
        }
        if monitor_mix {
            let inputs = (0..audio.len())
                .map(|index| format!("[out{index}]"))
                .collect::<String>();
            if audio.len() == 1 {
                graph.push_str(";[out0]anull[monitor_mix]");
            } else {
                graph.push_str(&format!(";{inputs}amix=inputs={}:duration=longest:normalize=0,atrim=end_sample={total_samples},asetpts=PTS-STARTPTS[monitor_mix]",audio.len()));
            }
        }
        let subtitle_dir = if video && s.burn_captions && !p.captions.is_empty() {
            let dir = tempfile::tempdir()?;
            let display = opencuts_core::composite_captions(&p.captions, 0, p.duration())?;
            std::fs::write(
                dir.path().join("captions.srt"),
                opencuts_core::to_srt(&display),
            )?;
            cmd.current_dir(dir.path());
            Some(dir)
        } else {
            None
        };
        cmd.args(["-filter_complex", &graph]);
        Ok(Sequence {
            command: cmd,
            _subtitle_dir: subtitle_dir,
        })
    }

    /// Backward compatible preset.
    pub fn export(&self, p: &Project, encoder: &str, target: &Path) -> Result<()> {
        self.render(
            p,
            &Settings {
                encoder: encoder.into(),
                ..Settings::default()
            },
            target,
        )
    }
    /// Render a validated sequence to a fresh file using its extension as container.
    pub fn render(&self, p: &Project, s: &Settings, target: &Path) -> Result<()> {
        let subset;
        let p = if let Some([start, end]) = s.interval {
            subset = p.interval(start, end)?;
            &subset
        } else {
            p
        };
        p.validate()?;
        ensure!(p.duration() > 0, "Empty sequence");
        ensure!(!target.exists(), "Choose a new output path");
        let ext = target
            .extension()
            .and_then(|e| e.to_str())
            .context("Missing extension")?
            .to_ascii_lowercase();
        s.validate(&ext)?;
        let video = !Settings::candidates(&ext).is_empty();
        let audio = if ext == "gif" { &[][..] } else { &s.tracks[..] };
        if video {
            let help = String::from_utf8_lossy(&checked(
                self.tool("ffmpeg")
                    .args(["-hide_banner", "-h", &format!("encoder={}", s.encoder)])
                    .output()?,
            )?)
            .into_owned();
            let formats = help
                .lines()
                .find_map(|line| {
                    line.split_once("Supported pixel formats:")
                        .map(|(_, list)| list)
                })
                .context(
                    "Encoder unavailable or unknown pixel support. Try libx264 with yuv420p",
                )?;
            ensure!(
                formats.split_whitespace().any(|v| v == s.pixel),
                "{} supports:{formats}",
                s.encoder
            );
        }
        if video
            && ["_nvenc", "_qsv", "_amf", "_videotoolbox"]
                .iter()
                .any(|suffix| s.encoder.ends_with(suffix))
        {
            self.test_device(s)?;
        }
        let mut sequence = self.sequence(p, s, video, audio, false)?;
        let cmd = &mut sequence.command;

        if video {
            cmd.args(["-map", "[video]"]);
            s.video_args(cmd);
        }
        for (j, track) in audio.iter().enumerate() {
            let name = p
                .clips
                .iter()
                .find_map(|c| c.audio.get(*track))
                .map_or("Silence", String::as_str);
            cmd.args([
                "-map",
                &format!("[out{j}]"),
                &format!("-metadata:s:a:{j}"),
                &format!("title={name}"),
            ]);
        }
        if !audio.is_empty() {
            let codec = match ext.as_str() {
                "webm" => "libopus",
                "wav" => "pcm_s24le",
                "flac" => "flac",
                "mp3" => "libmp3lame",
                _ => "aac",
            };
            cmd.args(["-c:a", codec, "-ar", &s.sample_rate.to_string()]);
            if !matches!(ext.as_str(), "wav" | "flac") {
                cmd.args(["-b:a", &format!("{}k", s.audio_kbps)]);
            }
        }
        let folder = target
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let file = NamedTempFile::new_in(folder)?;
        let mux = if ext == "mkv" { "matroska" } else { &ext };
        checked(cmd.args(["-f",mux,"-y"]).arg(file.path().canonicalize()?).output()?).with_context(||format!("Cannot encode {ext}. Check device, color metadata and rates. Try MP4 libx264 yuv420p, Source color, 48000 Hz"))?;
        let report = checked(
            self.tool("ffprobe")
                .args([
                    "-v",
                    "error",
                    "-show_entries",
                    "stream=codec_type,width,height,sample_rate,pix_fmt",
                    "-of",
                    "json",
                ])
                .arg(file.path())
                .output()?,
        )?;
        let metadata: Value = serde_json::from_slice(&report)?;
        let streams = metadata["streams"]
            .as_array()
            .context("No output streams")?;
        let picture = streams.iter().find(|v| v["codec_type"] == "video");
        if video {
            let stream = picture.context("Video missing from output")?;
            ensure!(
                stream["width"] == s.width && stream["height"] == s.height,
                "Encoder changed resolution. Try software encoding"
            );
            ensure!(
                ext == "gif" || stream["pix_fmt"] == s.pixel,
                "Encoder produced {} instead of {}. Try a different pixel format",
                stream["pix_fmt"],
                s.pixel
            );
        }
        let sound: Vec<_> = streams
            .iter()
            .filter(|v| v["codec_type"] == "audio")
            .collect();
        ensure!(sound.len() == audio.len(), "Unexpected audio stream count");
        for stream in sound {
            ensure!(
                stream["sample_rate"]
                    .as_str()
                    .and_then(|v| v.parse::<u32>().ok())
                    == Some(s.sample_rate),
                "Sample rate changed. Try 48000 Hz"
            );
        }
        file.persist_noclobber(target)?;
        Ok(())
    }
}

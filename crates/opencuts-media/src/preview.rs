//! Bounded raw preview streams driven by the same FFmpeg sequence as export.
use super::export::Sequence;
use super::*;
use opencuts_core::Project;
use std::io::{ErrorKind, Read};
use std::process::Stdio;
use std::sync::mpsc::{self, Receiver};
use std::thread;

/// RGB24 image dimensions. Timeline playback uses a fixed 30 Hz monitor clock.
pub const SIZE: [usize; 2] = [640, 360];
pub const RATE: u64 = 30;
/// Map a monitor frame to timeline nanoseconds without incremental rounding.
pub fn timestamp(frame: u64) -> u64 {
    ((frame as u128 * 1_000_000_000).div_ceil(RATE as u128)).min(u64::MAX as u128) as u64
}

/// A live decoder holds at most two queued blocks. Dropping it cancels FFmpeg.
pub struct Pipe {
    child: Child,
    pub blocks: Receiver<Result<Vec<u8>>>,
    _subtitle_dir: Option<tempfile::TempDir>,
}
impl Drop for Pipe {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
fn read_block(r: &mut impl Read, n: usize) -> Result<Option<Vec<u8>>> {
    let mut buf = vec![0; n];
    let mut offset = 0;
    while offset < n {
        match r.read(&mut buf[offset..]) {
            Ok(0) => break,
            Ok(k) => offset += k,
            Err(e) if e.kind() == ErrorKind::Interrupted => continue,
            Err(e) => return Err(e.into()),
        }
    }
    buf.truncate(offset);
    Ok((offset > 0).then_some(buf))
}
impl Pipe {
    fn start(mut sequence: Sequence, block: usize) -> Result<Self> {
        let mut child = sequence
            .command
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        let mut stdout = child.stdout.take().context("Missing preview output")?;
        let mut stderr = child.stderr.take().context("Missing decoder log")?;
        let (tx, blocks) = mpsc::sync_channel(2);
        thread::spawn(move || {
            let mut log = Vec::new();
            let _ = stderr.by_ref().take(8192).read_to_end(&mut log);
            let _ = std::io::copy(&mut stderr, &mut std::io::sink());
            if !log.is_empty() {
                let _ = tx.send(Err(anyhow::anyhow!("{}", String::from_utf8_lossy(&log))));
            }
        });
        // A separate bounded reader allows the controller to cancel a blocked seek.
        let (out, rx) = mpsc::sync_channel(2);
        thread::spawn(move || {
            loop {
                match read_block(&mut stdout, block) {
                    Ok(Some(bytes)) => {
                        if out.send(Ok(bytes)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(e) => {
                        let _ = out.send(Err(e));
                        break;
                    }
                }
            }
            if let Ok(error) = blocks.recv() {
                let _ = out.send(error);
            }
        });
        Ok(Self {
            child,
            blocks: rx,
            _subtitle_dir: sequence._subtitle_dir,
        })
    }
}
impl Tools {
    /// Decode RGB24 frames from a validated timeline. Single-frame seeks exit immediately.
    pub fn preview(&self, p: &Project, still: bool) -> Result<Pipe> {
        p.validate()?;
        ensure!(p.duration() > 0, "Empty preview");
        let s = Settings {
            width: SIZE[0] as u32,
            height: SIZE[1] as u32,
            fps: RATE.to_string(),
            pixel: "rgb24".into(),
            ..Default::default()
        };
        let mut sequence = self.sequence(p, &s, true, &[], false)?;
        sequence.command.args(["-map", "[video]"]);
        if still {
            sequence.command.args(["-frames:v", "1"]);
        }
        sequence
            .command
            .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"]);
        Pipe::start(sequence, SIZE[0] * SIZE[1] * 3)
    }
    /// Decode an audio ordinal to stereo signed 16-bit little-endian PCM at 48 kHz.
    pub fn monitor(&self, p: &Project, track: usize) -> Result<Pipe> {
        p.validate()?;
        ensure!(!p.clips.is_empty(), "Empty preview");
        let mut sequence = self.sequence(p, &Settings::default(), false, &[track], false)?;
        sequence.command.args([
            "-map", "[out0]", "-f", "s16le", "-ac", "2", "-ar", "48000", "pipe:1",
        ]);
        Pipe::start(sequence, 48000 * 4 / RATE as usize)
    }

    /// Decode all project audio stream ordinals as one stereo 48 kHz monitor mix.
    /// Per-clip edits and project Mute/Solo states use the export filter path.
    pub fn monitor_mix(&self, p: &Project) -> Result<Pipe> {
        p.validate()?;
        ensure!(!p.clips.is_empty(), "Empty preview");
        let count = p
            .clips
            .iter()
            .map(|clip| clip.audio.len())
            .max()
            .unwrap_or(0);
        ensure!(count > 0, "No audio streams to mix");
        let tracks = (0..count).collect::<Vec<_>>();
        let mut sequence = self.sequence(p, &Settings::default(), false, &tracks, true)?;
        sequence.command.args([
            "-map",
            "[monitor_mix]",
            "-f",
            "s16le",
            "-ac",
            "2",
            "-ar",
            "48000",
            "pipe:1",
        ]);
        Pipe::start(sequence, 48000 * 4 / RATE as usize)
    }
}

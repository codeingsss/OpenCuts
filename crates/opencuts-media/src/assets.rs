//! Lightweight source summaries. Run all functions on a background worker.
use super::*;
use opencuts_core::MediaKind;
use std::{io::Read, process::Stdio};
pub const THUMB: [usize; 2] = [192, 108];
impl Tools {
    /// Return one RGB24 image from the source, preserving aspect ratio.
    pub fn thumbnail(&self, clip: &Clip) -> Result<Vec<u8>> {
        self.tile(clip, clip.duration / 10)
    }
    /// Sample a source timestamp in nanoseconds. The time must be within the file.
    pub fn tile(&self, clip: &Clip, ns: u64) -> Result<Vec<u8>> {
        ensure!(ns < clip.duration, "Frame outside source");
        ensure!(
            clip.path.is_file(),
            "Missing media: {}",
            clip.path.display()
        );
        let mut command = self.tool("ffmpeg");
        if clip.kind == MediaKind::Image {
            command.args(["-loop", "1", "-framerate", "30"]);
        }
        let position = if clip.kind == MediaKind::Image {
            0.
        } else {
            ns as f64 / 1e9
        };
        let bytes = checked(
            command
                .args([
                    "-v",
                    "error",
                    "-nostdin",
                    "-protocol_whitelist",
                    "file",
                    "-ss",
                    &format!("{position:.6}"),
                    "-i",
                ])
                .arg(&clip.path)
                .args([
                    "-map",
                    "0:V:0",
                    "-frames:v",
                    "1",
                    "-vf",
                    "scale=192:108:force_original_aspect_ratio=decrease:reset_sar=1,pad=192:108:(ow-iw)/2:(oh-ih)/2",
                    "-pix_fmt",
                    "rgb24",
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ])
                .output()?,
        )?;
        ensure!(
            bytes.len() == THUMB[0] * THUMB[1] * 3,
            "Unable to read thumbnail"
        );
        Ok(bytes)
    }
    /// Return up to 2048 peak bins of the first stereo pair, normalized to [0,1].
    /// Decoded PCM is discarded after each 8 KiB block.
    pub fn peaks(&self, clip: &Clip) -> Result<Vec<f32>> {
        self.peaks_for(clip, 0)
    }
    /// Decode a source stream's waveform into up to 2048 normalized peak bins.
    pub fn peaks_for(&self, clip: &Clip, stream: usize) -> Result<Vec<f32>> {
        if clip.audio.is_empty() {
            return Ok(Vec::new());
        }
        ensure!(
            stream < clip.audio.len(),
            "Audio stream {stream} unavailable"
        );
        let mut child = self
            .tool("ffmpeg")
            .args([
                "-v",
                "error",
                "-nostdin",
                "-protocol_whitelist",
                "file",
                "-i",
            ])
            .arg(&clip.path)
            .args([
                "-map",
                &format!("0:a:{stream}"),
                "-ac",
                "2",
                "-ar",
                "8000",
                "-f",
                "s16le",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .spawn()?;
        let mut bins = vec![0_f32; 2048];
        let samples = (clip.duration as u128 * 16000 / 1_000_000_000).max(1);
        let mut cursor = 0u128;
        let mut bytes = [0; 8192];
        let mut carry = 0;
        let mut pipe = child.stdout.take().context("Missing waveform stream")?;
        let read = loop {
            let n = match pipe.read(&mut bytes[carry..]) {
                Ok(0) => break Ok(()),
                Ok(n) => n + carry,
                Err(e) => break Err(e),
            };
            for pair in bytes[..n].chunks_exact(2) {
                let i = (cursor * 2048 / samples).min(2047) as usize;
                let amplitude =
                    i16::from_le_bytes([pair[0], pair[1]]).unsigned_abs() as f32 / 32768.;
                bins[i] = bins[i].max(amplitude);
                cursor += 1;
            }
            carry = n % 2;
            if carry == 1 {
                bytes[0] = bytes[n - 1];
            }
        };
        drop(pipe);
        let status = child.wait()?;
        read?;
        ensure!(status.success(), "Waveform decode failed");
        Ok(bins)
    }
}

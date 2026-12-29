use super::*;
use opencuts_core::Project;
use tempfile::NamedTempFile;

impl Tools {
    /// Encode the sequence as letterboxed MP4 with the first audio stream or silence.
    /// Only creates a new file. Commit only after encoding succeeds.
    pub fn export(&self, project: &Project, encoder: &str, target: &Path) -> Result<()> {
        project.validate()?;
        ensure!(!project.clips.is_empty(), "Empty sequence");
        ensure!(
            target.extension().is_some_and(|e| e == "mp4"),
            "Expected .mp4"
        );
        ensure!(
            matches!(
                encoder,
                "libx264"
                    | "libx265"
                    | "libaom-av1"
                    | "libsvtav1"
                    | "mpeg4"
                    | "h264_nvenc"
                    | "h264_qsv"
                    | "h264_amf"
            ),
            "Unsupported MP4 encoder. Try libx264"
        );
        let mut cmd = self.tool("ffmpeg");
        cmd.args(["-v", "error", "-nostdin"]);
        let mut graph = String::new();
        let mut inputs = String::new();
        for (i, c) in project.clips.iter().enumerate() {
            ensure!(c.path.is_file(), "Missing media: {}", c.path.display());
            let len = format!("{:.9}", (c.end - c.start) as f64 / 1e9);
            cmd.args([
                "-protocol_whitelist",
                "file",
                "-ss",
                &format!("{:.9}", c.start as f64 / 1e9),
                "-t",
                &len,
                "-i",
            ])
            .arg(&c.path);
            graph.push_str(&format!("[{i}:V:0]setpts=PTS-STARTPTS,scale=1280:720:force_original_aspect_ratio=decrease,pad=1280:720:(ow-iw)/2:(oh-ih)/2,setsar=1,fps=30[v{i}];"));
            if c.audio.is_empty() {
                graph.push_str(&format!("anullsrc=r=48000:cl=stereo:d={len}[a{i}];"));
            } else {
                graph.push_str(&format!("[{i}:a:0]aresample=48000:async=1:first_pts=0,aformat=channel_layouts=stereo,apad,atrim=duration={len}[a{i}];"));
            }
            inputs.push_str(&format!("[v{i}][a{i}]"));
        }
        graph.push_str(&format!(
            "{inputs}concat=n={}:v=1:a=1[v][a]",
            project.clips.len()
        ));
        ensure!(!target.exists(), "Choose a new output path");
        let file = NamedTempFile::new_in(target.parent().context("Missing folder")?)?;
        checked(
            cmd.args([
                "-filter_complex",
                &graph,
                "-map",
                "[v]",
                "-map",
                "[a]",
                "-pix_fmt",
                "yuv420p",
                "-c:v",
                encoder,
                "-c:a",
                "aac",
                "-f",
                "mp4",
                "-y",
            ])
            .arg(file.path())
            .output()?,
        )?;
        file.persist_noclobber(target)?;
        Ok(())
    }
}

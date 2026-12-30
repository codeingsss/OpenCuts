//! Nonlinear timeline project model. All time values are nanoseconds.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Non-destructive adjustments. Position is a percentage of the output canvas.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Adjust {
    pub scale: u16,
    pub x: i16,
    pub y: i16,
    pub rotation: i16,
    pub flip: bool,
    pub gain_db: i16,
    pub mute: bool,
}
impl Default for Adjust {
    fn default() -> Self {
        Self {
            scale: 100,
            x: 0,
            y: 0,
            rotation: 0,
            flip: false,
            gain_db: 0,
            mute: false,
        }
    }
}
/// Half-open video interval with an absolute local source.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Clip {
    /// Zero-based timeline lane. Version 1 projects without this field use V1.
    #[serde(default)]
    pub track: u8,
    /// Whether the source is motion video, audio-only, or a still image.
    #[serde(default)]
    pub kind: MediaKind,
    pub path: PathBuf,
    pub start: u64,
    pub end: u64,
    pub duration: u64,
    pub codec: String,
    pub audio: Vec<String>,
    /// Optional non-destructive gain and mute state per source audio stream.
    /// Missing entries use [`AudioEdit::default`], preserving version 1 projects.
    #[serde(default)]
    pub audio_edits: Vec<AudioEdit>,
    #[serde(default)]
    pub adjust: Adjust,
}

/// Kind of local media backing a clip. Old projects default to motion video.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(rename_all = "snake_case")]
pub enum MediaKind {
    #[default]
    Video,
    Audio,
    Image,
}

/// Per-source-stream audio controls. Gain is in whole decibels.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct AudioEdit {
    pub gain_db: i16,
    pub mute: bool,
    /// Stereo balance: full left (-100), center (0), full right (100).
    pub pan: i16,
}

/// Versioned project snapshot.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Project {
    pub version: u32,
    pub clips: Vec<Clip>,
}
impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            clips: vec![],
        }
    }
}

/// Indices refer to the current sequence, before mutation.
#[derive(Serialize, Deserialize, Debug)]
pub enum Command {
    Append(Clip),
    Remove(usize),
    Adjust {
        index: usize,
        value: Adjust,
    },
    /// Set one source audio stream's gain and mute state.
    AudioAdjust {
        index: usize,
        track: usize,
        value: AudioEdit,
    },
    /// Move one clip to a video lane. Clips remain sequential within each lane.
    AssignTrack {
        index: usize,
        track: u8,
    },
    /// Move a clip to a final index, closing the old gap and inserting at the destination.
    Move {
        index: usize,
        to: usize,
    },
    /// Copy a clip directly after its current position.
    Duplicate(usize),
    /// Replace all references to the selected path without losing trims or splits.
    Relink {
        index: usize,
        source: Clip,
    },
    Trim {
        index: usize,
        start: u64,
        end: u64,
    },
    Split {
        index: usize,
        at: u64,
    },
}

impl Project {
    /// Reject unsupported versions, invalid intervals and duration overflow.
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported project version");
        let mut totals = HashMap::<u8, u64>::new();
        for c in &self.clips {
            ensure!(
                c.path.is_absolute() && c.start < c.end && c.end <= c.duration,
                "Invalid source or range"
            );
            ensure!(c.track < 8, "Timeline supports tracks V1 through V8");
            let a = c.adjust;
            ensure!(
                (1..=400).contains(&a.scale)
                    && (-100..=100).contains(&a.x)
                    && (-100..=100).contains(&a.y)
                    && (-360..=360).contains(&a.rotation)
                    && (-90..=24).contains(&a.gain_db),
                "Invalid clip adjustment"
            );
            ensure!(c.audio_edits.len() <= c.audio.len(), "Invalid audio edits");
            ensure!(
                c.audio_edits.iter().all(|edit| {
                    (-90..=24).contains(&edit.gain_db) && (-100..=100).contains(&edit.pan)
                }),
                "Invalid audio stream adjustment"
            );
            let total = totals.entry(c.track).or_default();
            *total = total
                .checked_add(c.end - c.start)
                .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
        }
        Ok(())
    }
    /// Total duration in nanoseconds of a validated project.
    pub fn duration(&self) -> u64 {
        let mut ends = HashMap::<u8, u64>::new();
        for clip in &self.clips {
            *ends.entry(clip.track).or_default() += clip.end - clip.start;
        }
        ends.values().copied().max().unwrap_or_default()
    }
    /// Start time of a clip in its lane's sequential order, in nanoseconds.
    pub fn clip_start(&self, index: usize) -> Option<u64> {
        let clip = self.clips.get(index)?;
        Some(
            self.clips[..index]
                .iter()
                .filter(|previous| previous.track == clip.track)
                .map(|previous| previous.end - previous.start)
                .sum(),
        )
    }
    /// Number of lanes needed to display the highest assigned track.
    pub fn track_count(&self) -> usize {
        self.clips
            .iter()
            .map(|clip| usize::from(clip.track) + 1)
            .max()
            .unwrap_or(1)
    }
    /// Map timeline nanoseconds to a clip index and absolute source nanoseconds.
    /// An exact edit boundary belongs to the clip on its right.
    pub fn locate(&self, time: u64) -> Option<(usize, u64)> {
        let mut found: Option<(usize, u64)> = None;
        for (i, c) in self.clips.iter().enumerate() {
            let start = self.clip_start(i)?;
            let len = c.end - c.start;
            if time >= start
                && time < start + len
                && found.is_none_or(|(previous, _)| c.track > self.clips[previous].track)
            {
                found = Some((i, c.start + time - start));
            }
        }
        found
    }
    /// Slice the timeline at [start,end) in nanoseconds without changing source offsets.
    /// Reject empty or out-of-bounds requests.
    pub fn interval(&self, start: u64, end: u64) -> Result<Self> {
        self.validate()?;
        ensure!(start < end, "End must be after start");
        let mut result = Project::default();
        let mut cursors = HashMap::<u8, u64>::new();
        for clip in &self.clips {
            let cursor = cursors.entry(clip.track).or_default();
            let limit = *cursor + (clip.end - clip.start);
            if start < limit && end > *cursor {
                let mut trimmed = clip.clone();
                trimmed.start = clip.start + (start.max(*cursor) - *cursor);
                trimmed.end = clip.start + (end.min(limit) - *cursor);
                result.clips.push(trimmed);
            }
            *cursor = limit;
        }
        ensure!(
            end <= self.duration(),
            "Requested end exceeds sequence duration"
        );
        Ok(result)
    }

    /// Return a validated snapshot. Failed edits leave the caller's state intact.
    pub fn apply(&self, cmd: Command) -> Result<Self> {
        let mut next = self.clone();
        let clips = &mut next.clips;
        match cmd {
            Command::AudioAdjust {
                index,
                track,
                value,
            } => {
                ensure!(
                    (-90..=24).contains(&value.gain_db) && (-100..=100).contains(&value.pan),
                    "Invalid audio stream adjustment"
                );
                let c = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                ensure!(track < c.audio.len(), "Missing audio stream");
                c.audio_edits.resize(c.audio.len(), AudioEdit::default());
                c.audio_edits[track] = value;
            }
            Command::AssignTrack { index, track } => {
                ensure!(track < 8, "Timeline supports tracks V1 through V8");
                clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?
                    .track = track;
            }
            Command::Adjust { index, value } => {
                let c = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                c.adjust = value;
            }
            Command::Append(c) => clips.push(c),
            Command::Move { index, to } => {
                ensure!(index < clips.len() && to < clips.len(), "Missing clip");
                let c = clips.remove(index);
                clips.insert(to, c);
            }
            Command::Duplicate(i) => {
                ensure!(i < clips.len(), "Missing clip");
                clips.insert(i + 1, clips[i].clone());
            }
            Command::Relink { index, source } => {
                let old = clips
                    .get(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?
                    .path
                    .clone();
                for c in clips.iter_mut().filter(|c| c.path == old) {
                    ensure!(
                        c.end <= source.duration,
                        "Replacement is shorter than an existing trim"
                    );
                    let (start, end) = (c.start, c.end);
                    let adjust = c.adjust;
                    let audio_edits = c.audio_edits.clone();
                    let track = c.track;
                    *c = source.clone();
                    c.adjust = adjust;
                    c.audio_edits = audio_edits.into_iter().take(c.audio.len()).collect();
                    c.track = track;
                    c.start = start;
                    c.end = end;
                }
            }
            Command::Remove(i) => {
                ensure!(i < clips.len(), "Missing clip");
                clips.remove(i);
            }
            Command::Trim { index, start, end } => {
                let c = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                c.start = start;
                c.end = end;
            }
            Command::Split { index, at } => {
                let c = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                let mut right = c.clone();
                right.start = at;
                c.end = at;
                clips.insert(index + 1, right);
            }
        }
        next.validate()?;
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stream_edits_are_independent_and_legacy_clips_load() -> Result<()> {
        let legacy = serde_json::json!({
            "path": std::env::current_exe()?.to_string_lossy(),
            "start": 0,
            "end": 100,
            "duration": 100,
            "codec": "h264",
            "audio": ["Mix", "Mic"],
            "adjust": Adjust::default(),
        });
        let clip: Clip = serde_json::from_value(legacy)?;
        assert_eq!(clip.kind, MediaKind::Video);
        assert!(clip.audio_edits.is_empty());
        let p = Project::default().apply(Command::Append(clip))?;
        let p = p.apply(Command::AudioAdjust {
            index: 0,
            track: 1,
            value: AudioEdit {
                gain_db: 7,
                mute: false,
                pan: 0,
            },
        })?;
        assert_eq!(p.clips[0].audio_edits[0], AudioEdit::default());
        assert_eq!(
            p.clips[0].audio_edits[1],
            AudioEdit {
                gain_db: 7,
                mute: false,
                pan: 0,
            }
        );
        assert!(
            p.apply(Command::AudioAdjust {
                index: 0,
                track: 2,
                value: AudioEdit::default()
            })
            .is_err()
        );
        let split = p.apply(Command::Split { index: 0, at: 50 })?;
        assert_eq!(split.clips[1].audio_edits[1].gain_db, 7);
        let mut replacement = p.clips[0].clone();
        replacement.path = replacement.path.with_extension("mkv");
        let linked = p.apply(Command::Relink {
            index: 0,
            source: replacement.clone(),
        })?;
        assert_eq!(linked.clips[0].audio_edits[1].gain_db, 7);
        replacement.audio.truncate(1);
        let linked = p.apply(Command::Relink {
            index: 0,
            source: replacement,
        })?;
        assert_eq!(linked.clips[0].audio_edits, [AudioEdit::default()]);
        Ok(())
    }
    #[test]
    fn split_preserves_range() -> Result<()> {
        let p = Project::default().apply(Command::Append(Clip {
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe()?,
            start: 10,
            end: 20,
            duration: 30,
            codec: "test".into(),
            adjust: Adjust::default(),
            audio: vec![],
            audio_edits: vec![],
        }))?;
        for at in [0, 10, 20, 21] {
            assert!(p.apply(Command::Split { index: 0, at }).is_err());
        }
        let q = p.apply(Command::Split { index: 0, at: 14 })?;
        assert_eq!((q.clips[0].end, q.clips[1].start), (14, 14));
        assert_eq!(q.duration(), 10);
        assert_eq!(q.locate(4), Some((1, 14)));
        assert_eq!(q.locate(10), None);
        let slice = q.interval(2, 8)?;
        assert_eq!(slice.clips[0].start, 12);
        assert_eq!(slice.clips[1].end, 18);
        let moved = q.apply(Command::Move { index: 1, to: 0 })?;
        assert_eq!(moved.clips[0], q.clips[1]);
        let copied = moved.apply(Command::Duplicate(0))?;
        assert_eq!(copied.clips[1], copied.clips[0]);
        let mut source = q.clips[0].clone();
        source.path = source.path.with_extension("new");
        let linked = q.apply(Command::Relink {
            index: 0,
            source: source.clone(),
        })?;
        assert!(linked.clips.iter().all(|c| c.path == source.path));
        source.duration = 19;
        assert!(q.apply(Command::Relink { index: 0, source }).is_err());
        assert!(p.interval(0, 11).is_err());
        assert_eq!(p.clips.len(), 1);
        Ok(())
    }

    #[test]
    fn independent_video_lanes_overlap_and_slice_together() -> Result<()> {
        let clip = |track, len| Clip {
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start: 0,
            end: len,
            duration: len,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project::default()
            .apply(Command::Append(clip(0, 4_000_000_000)))?
            .apply(Command::Append(clip(1, 2_000_000_000)))?;
        assert_eq!(project.track_count(), 2);
        assert_eq!(project.duration(), 4_000_000_000);
        assert_eq!(project.clip_start(1), Some(0));
        assert_eq!(project.locate(500_000_000), Some((1, 500_000_000)));
        assert_eq!(project.locate(2_500_000_000), Some((0, 2_500_000_000)));
        let slice = project.interval(1_000_000_000, 3_000_000_000)?;
        assert_eq!(slice.duration(), 2_000_000_000);
        assert_eq!(slice.clips.len(), 2);
        assert_eq!(
            (slice.clips[0].start, slice.clips[0].end),
            (1_000_000_000, 3_000_000_000)
        );
        assert_eq!(slice.clips[1].start, 1_000_000_000);
        assert_eq!(slice.locate(0), Some((1, 1_000_000_000)));
        Ok(())
    }
}

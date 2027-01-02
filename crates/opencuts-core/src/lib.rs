//! Nonlinear timeline project model. All time values are nanoseconds.
mod captions;
mod commands;
mod markers;
use anyhow::{Result, ensure};
pub use captions::{Caption, composite_captions, parse_srt, to_srt};
pub use commands::{CommandRequest, CommandSpec};
pub use markers::Marker;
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
    /// Explicit timeline start. Missing fields retain the original lane-local sequential layout.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline_start: Option<u64>,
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
    /// Sequence markers in strictly increasing timeline nanoseconds.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub markers: Vec<Marker>,
    /// Plain-text captions in strictly increasing start-time order.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub captions: Vec<Caption>,
    /// Video lane controls. Old projects default every lane to visible and unlocked.
    #[serde(default, skip_serializing_if = "all_tracks_default")]
    pub tracks: [TrackState; 8],
    /// Per-stream audio bus controls, indexed by source audio ordinal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub audio_tracks: Vec<AudioTrackState>,
}

/// Project-wide mute and solo state for one audio stream ordinal.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct AudioTrackState {
    pub mute: bool,
    pub solo: bool,
}

/// Per-video-lane edit protection and video visibility.
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct TrackState {
    pub locked: bool,
    pub visible: bool,
}

impl Default for TrackState {
    fn default() -> Self {
        Self {
            locked: false,
            visible: true,
        }
    }
}

fn all_tracks_default(tracks: &[TrackState; 8]) -> bool {
    tracks.iter().all(|state| *state == TrackState::default())
}
impl Default for Project {
    fn default() -> Self {
        Self {
            version: 1,
            clips: vec![],
            markers: vec![],
            captions: vec![],
            tracks: [TrackState::default(); 8],
            audio_tracks: vec![],
        }
    }
}

/// Indices refer to the current sequence, before mutation.
#[derive(Serialize, Deserialize, Debug)]
pub enum Command {
    Append(Clip),
    /// Add a named marker at an absolute timeline time in nanoseconds.
    AddMarker {
        at: u64,
        label: String,
    },
    /// Move a marker without changing clips or export duration.
    MoveMarker {
        from: u64,
        to: u64,
    },
    /// Change the marker label at a timeline time in nanoseconds.
    RenameMarker {
        at: u64,
        label: String,
    },
    /// Remove the marker at a timeline time in nanoseconds.
    RemoveMarker {
        at: u64,
    },
    /// Add a caption to the video timeline. Times are integer nanoseconds.
    AddCaption(Caption),
    /// Replace the caption starting at `from`, including its time and text.
    UpdateCaption {
        from: u64,
        caption: Caption,
    },
    /// Remove the caption starting at an absolute timeline time.
    RemoveCaption {
        at: u64,
    },
    /// Import multiple captions as one undoable edit. Existing captions remain.
    AddCaptions(Vec<Caption>),
    Remove(usize),
    /// Remove a set of clips in one undoable edit.
    RemoveMany(Vec<usize>),
    /// Remove selected clips and close their time ranges on the affected tracks.
    RippleRemove(Vec<usize>),
    Adjust {
        index: usize,
        value: Adjust,
    },
    AdjustMany(Vec<(usize, Adjust)>),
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
    /// Place a clip at an absolute time on a video lane.
    Place {
        index: usize,
        track: u8,
        start: u64,
    },
    /// Move several selected clips while preserving each clip's relative position.
    PlaceMany(Vec<(usize, u8, u64)>),
    /// Move a clip to a final index, closing the old gap and inserting at the destination.
    Move {
        index: usize,
        to: usize,
    },
    /// Copy a clip directly after its current position.
    Duplicate(usize),
    /// Duplicate a selected group to the right of its current time range.
    DuplicateMany(Vec<usize>),
    /// Paste a clip group at a timeline position while preserving its internal offsets.
    PasteMany {
        clips: Vec<Clip>,
        start: u64,
    },
    /// Replace all references to the selected path without losing trims or splits.
    Relink {
        index: usize,
        source: Clip,
    },
    Trim {
        index: usize,
        start: u64,
        end: u64,
        timeline_start: u64,
    },
    Split {
        index: usize,
        at: u64,
    },
    /// Split every clip crossing the absolute timeline timestamp (nanoseconds).
    SplitAllAt {
        at: u64,
    },
    /// Trim before or after an absolute timeline timestamp, closing the gap on its track.
    RippleTrim {
        index: usize,
        at: u64,
        trim_before: bool,
    },
    /// Move the shared boundary of adjacent clips on one track to an absolute
    /// timeline timestamp in nanoseconds. Both source ranges change together;
    /// the pair's outer timeline edges and all other clips stay fixed.
    Roll {
        left: usize,
        right: usize,
        at: u64,
    },
    /// Shift one clip's source window to an absolute source timestamp in
    /// nanoseconds. Its visible length and timeline position stay fixed.
    Slip {
        index: usize,
        start: u64,
    },
    /// Move the middle of three touching clips to an absolute timeline start
    /// in nanoseconds. The middle source window and the outer timeline edges
    /// stay fixed; both neighboring source ranges change by the same offset.
    Slide {
        left: usize,
        middle: usize,
        right: usize,
        start: u64,
    },
    /// Set a video lane's lock and visibility state. Track is zero-based.
    SetTrackState {
        track: u8,
        state: TrackState,
    },
    /// Set project-wide audio stream mute and solo controls. Track is zero-based.
    SetAudioTrackState {
        track: usize,
        state: AudioTrackState,
    },
}

impl Project {
    /// Reject unsupported versions, invalid intervals and duration overflow.
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported project version");
        markers::validate(&self.markers)?;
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
            let start = c.timeline_start.unwrap_or(*total);
            *total = (*total).max(
                start
                    .checked_add(c.end - c.start)
                    .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?,
            );
        }
        captions::validate(&self.captions)?;
        Ok(())
    }
    /// Total duration in nanoseconds of a validated project.
    pub fn duration(&self) -> u64 {
        let media = self
            .clips
            .iter()
            .zip(self.clip_starts())
            .map(|(clip, start)| start.saturating_add(clip.end - clip.start))
            .max()
            .unwrap_or_default();
        media.max(
            self.captions
                .iter()
                .map(|caption| caption.end)
                .max()
                .unwrap_or_default(),
        )
    }
    /// Compute absolute starts in one pass. Useful to paint or render large timelines.
    pub fn clip_starts(&self) -> Vec<u64> {
        let mut ends = HashMap::<u8, u64>::new();
        self.clips
            .iter()
            .map(|clip| {
                let end = ends.entry(clip.track).or_default();
                let start = clip.timeline_start.unwrap_or(*end);
                *end = (*end).max(start.saturating_add(clip.end.saturating_sub(clip.start)));
                start
            })
            .collect()
    }
    /// Start time of a clip in its lane's sequential order, in nanoseconds.
    pub fn clip_start(&self, index: usize) -> Option<u64> {
        self.clips.get(index)?;
        self.clip_starts().get(index).copied()
    }
    /// Number of lanes needed to display the highest assigned track.
    pub fn track_count(&self) -> usize {
        let clips = self
            .clips
            .iter()
            .map(|clip| usize::from(clip.track) + 1)
            .max()
            .unwrap_or(1);
        let configured = self
            .tracks
            .iter()
            .rposition(|state| *state != TrackState::default())
            .map_or(1, |index| index + 1);
        clips.max(configured)
    }
    /// Whether the video from a zero-based lane is shown in preview and export.
    pub fn track_visible(&self, track: u8) -> bool {
        self.tracks
            .get(usize::from(track))
            .is_none_or(|state| state.visible)
    }
    /// Whether edits that change clips on a zero-based lane are rejected.
    pub fn track_locked(&self, track: u8) -> bool {
        self.tracks
            .get(usize::from(track))
            .is_some_and(|state| state.locked)
    }
    /// Whether one audio stream ordinal is silent after project bus controls.
    pub fn audio_track_muted(&self, track: usize) -> bool {
        self.audio_tracks.get(track).is_some_and(|state| state.mute)
            || self.audio_tracks.iter().any(|state| state.solo)
                && !self.audio_tracks.get(track).is_some_and(|state| state.solo)
    }
    /// Map timeline nanoseconds to a clip index and absolute source nanoseconds.
    /// An exact edit boundary belongs to the clip on its right.
    pub fn locate(&self, time: u64) -> Option<(usize, u64)> {
        let starts = self.clip_starts();
        let mut found: Option<(usize, u64)> = None;
        for (i, c) in self.clips.iter().enumerate() {
            let start = starts[i];
            let len = c.end - c.start;
            if time >= start
                && time < start + len
                && self.track_visible(c.track)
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
        let mut result = Project {
            tracks: self.tracks,
            audio_tracks: self.audio_tracks.clone(),
            markers: markers::interval(&self.markers, start, end),
            captions: captions::composite_captions(&self.captions, start, end)?,
            ..Default::default()
        };
        let starts = self.clip_starts();
        for (index, clip) in self.clips.iter().enumerate() {
            let timeline_start = starts[index];
            let limit = timeline_start + (clip.end - clip.start);
            if start < limit && end > timeline_start {
                let mut trimmed = clip.clone();
                let visible_start = start.max(timeline_start);
                trimmed.start = clip.start + visible_start - timeline_start;
                trimmed.end = clip.start + end.min(limit) - timeline_start;
                trimmed.timeline_start = Some(visible_start - start);
                result.clips.push(trimmed);
            }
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
        let positions = self.clip_starts();
        let clips = &mut next.clips;
        match cmd {
            Command::AddMarker { at, label } => {
                markers::add(&mut next.markers, at, label)?;
            }
            Command::MoveMarker { from, to } => {
                markers::move_to(&mut next.markers, from, to)?;
            }
            Command::RenameMarker { at, label } => {
                markers::rename(&mut next.markers, at, label)?;
            }
            Command::RemoveMarker { at } => {
                markers::remove(&mut next.markers, at)?;
            }
            Command::AddCaption(caption) => {
                captions::add(&mut next.captions, caption)?;
            }
            Command::UpdateCaption { from, caption } => {
                captions::update(&mut next.captions, from, caption)?;
            }
            Command::RemoveCaption { at } => {
                captions::remove(&mut next.captions, at)?;
            }
            Command::AddCaptions(imported) => {
                ensure!(!imported.is_empty(), "No captions to import");
                for caption in imported {
                    captions::add(&mut next.captions, caption)?;
                }
            }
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
            Command::Place {
                index,
                track,
                start,
            } => {
                ensure!(track < 8, "Timeline supports tracks V1 through V8");
                let clip = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                clip.track = track;
                clip.timeline_start = Some(start);
            }
            Command::PlaceMany(placements) => {
                ensure!(!placements.is_empty(), "No clips to place");
                let mut seen = std::collections::HashSet::new();
                for (index, track, start) in placements {
                    ensure!(track < 8, "Timeline supports tracks V1 through V8");
                    ensure!(seen.insert(index), "Duplicate clip placement");
                    let clip = clips
                        .get_mut(index)
                        .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                    clip.track = track;
                    clip.timeline_start = Some(start);
                }
            }
            Command::Adjust { index, value } => {
                let c = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                c.adjust = value;
            }
            Command::AdjustMany(values) => {
                ensure!(!values.is_empty(), "No clips to adjust");
                let mut seen = std::collections::HashSet::new();
                for (index, value) in values {
                    ensure!(seen.insert(index), "Duplicate clip adjustment");
                    clips
                        .get_mut(index)
                        .ok_or_else(|| anyhow::anyhow!("Missing clip"))?
                        .adjust = value;
                }
            }
            Command::Append(c) => clips.push(c),
            Command::Move { index, to } => {
                ensure!(index < clips.len() && to < clips.len(), "Missing clip");
                let c = clips.remove(index);
                clips.insert(to, c);
            }
            Command::Duplicate(i) => {
                ensure!(i < clips.len(), "Missing clip");
                let mut duplicate = clips[i].clone();
                duplicate.timeline_start = Some(
                    self.clip_start(i)
                        .ok_or_else(|| anyhow::anyhow!("Missing clip position"))?
                        .checked_add(duplicate.end - duplicate.start)
                        .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?,
                );
                clips.insert(i + 1, duplicate);
            }
            Command::DuplicateMany(indices) => {
                ensure!(!indices.is_empty(), "No clips to duplicate");
                let mut unique = indices;
                unique.sort_unstable();
                unique.dedup();
                ensure!(
                    unique.iter().all(|index| *index < clips.len()),
                    "Missing clip"
                );
                let left = unique
                    .iter()
                    .map(|index| positions[*index])
                    .min()
                    .ok_or_else(|| anyhow::anyhow!("No clips to duplicate"))?;
                let right = unique.iter().try_fold(left, |end, index| {
                    let clip_end = positions[*index]
                        .checked_add(clips[*index].end - clips[*index].start)
                        .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                    Ok::<_, anyhow::Error>(end.max(clip_end))
                })?;
                let offset = right - left;
                let mut copies = Vec::with_capacity(unique.len());
                for index in unique {
                    let mut copy = clips[index].clone();
                    copy.timeline_start = Some(
                        positions[index]
                            .checked_add(offset)
                            .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?,
                    );
                    copies.push(copy);
                }
                clips.extend(copies);
            }
            Command::PasteMany {
                clips: mut pasted,
                start,
            } => {
                ensure!(!pasted.is_empty(), "Clipboard is empty");
                let first = pasted
                    .iter()
                    .map(|clip| clip.timeline_start.unwrap_or_default())
                    .min()
                    .unwrap_or_default();
                for clip in &mut pasted {
                    let offset = clip
                        .timeline_start
                        .unwrap_or_default()
                        .saturating_sub(first);
                    clip.timeline_start = Some(
                        start
                            .checked_add(offset)
                            .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?,
                    );
                }
                clips.extend(pasted);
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
                    let timeline_start = c.timeline_start;
                    *c = source.clone();
                    c.adjust = adjust;
                    c.audio_edits = audio_edits.into_iter().take(c.audio.len()).collect();
                    c.track = track;
                    c.timeline_start = timeline_start;
                    c.start = start;
                    c.end = end;
                }
            }
            Command::Remove(i) => {
                ensure!(i < clips.len(), "Missing clip");
                clips.remove(i);
            }
            Command::RemoveMany(indices) => {
                ensure!(!indices.is_empty(), "No clips to remove");
                let mut unique = indices;
                unique.sort_unstable();
                unique.dedup();
                ensure!(
                    unique.iter().all(|index| *index < clips.len()),
                    "Missing clip"
                );
                for index in unique.into_iter().rev() {
                    clips.remove(index);
                }
            }
            Command::RippleRemove(indices) => {
                ensure!(!indices.is_empty(), "No clips to remove");
                let mut unique = indices;
                unique.sort_unstable();
                unique.dedup();
                ensure!(
                    unique.iter().all(|index| *index < clips.len()),
                    "Missing clip"
                );
                let mut ranges = Vec::<(u8, u64, u64)>::new();
                for index in &unique {
                    let clip = &clips[*index];
                    let start = positions[*index];
                    let end = start
                        .checked_add(clip.end - clip.start)
                        .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                    ranges.push((clip.track, start, end));
                }
                ranges.sort_unstable();
                let mut merged = Vec::<(u8, u64, u64)>::new();
                for (track, start, end) in ranges {
                    if let Some(last) = merged.last_mut()
                        && last.0 == track
                        && start <= last.2
                    {
                        last.2 = last.2.max(end);
                    } else {
                        merged.push((track, start, end));
                    }
                }
                for (index, clip) in clips.iter_mut().enumerate() {
                    if merged.iter().any(|(track, _, _)| *track == clip.track) {
                        clip.timeline_start = Some(positions[index]);
                    }
                }
                for index in unique.iter().rev() {
                    clips.remove(*index);
                }
                for clip in clips.iter_mut() {
                    let start = clip.timeline_start.unwrap_or_default();
                    let mut shift = 0u64;
                    for (track, from, to) in &merged {
                        if clip.track != *track {
                            continue;
                        }
                        let end = start
                            .checked_add(clip.end - clip.start)
                            .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                        ensure!(
                            end <= *from || start >= *to,
                            "Ripple delete crosses another clip on the same track"
                        );
                        if *to <= start {
                            shift = shift
                                .checked_add(to - from)
                                .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                        }
                    }
                    if shift > 0 {
                        clip.timeline_start = Some(start - shift);
                    }
                }
            }
            Command::Trim {
                index,
                start,
                end,
                timeline_start,
            } => {
                let track = clips
                    .get(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?
                    .track;
                for (position, clip) in clips.iter_mut().enumerate() {
                    if clip.track == track && clip.timeline_start.is_none() {
                        clip.timeline_start = Some(positions[position]);
                    }
                }
                let c = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                c.start = start;
                c.end = end;
                c.timeline_start = Some(timeline_start);
            }
            Command::Split { index, at } => {
                let position = self
                    .clip_start(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                let c = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                ensure!(c.start < at && at < c.end, "Split must be inside the clip");
                let mut right = c.clone();
                right.timeline_start = Some(position + (at - c.start));
                right.start = at;
                c.end = at;
                clips.insert(index + 1, right);
            }
            Command::SplitAllAt { at } => {
                let targets = clips
                    .iter()
                    .enumerate()
                    .filter_map(|(index, clip)| {
                        let position = positions[index];
                        (position < at && at < position.saturating_add(clip.end - clip.start))
                            .then_some(index)
                    })
                    .collect::<Vec<_>>();
                ensure!(!targets.is_empty(), "No clips cross the playhead");
                for index in targets.into_iter().rev() {
                    let clip = &mut clips[index];
                    let source_at = clip.start + (at - positions[index]);
                    let mut right = clip.clone();
                    right.timeline_start = Some(at);
                    right.start = source_at;
                    clip.end = source_at;
                    clips.insert(index + 1, right);
                }
            }
            Command::RippleTrim {
                index,
                at,
                trim_before,
            } => {
                let clip = clips
                    .get(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                let position = positions[index];
                let end = position + (clip.end - clip.start);
                ensure!(
                    position < at && at < end,
                    "Playhead must be inside the clip"
                );
                let track = clip.track;
                for (other_index, other) in clips.iter().enumerate() {
                    if other_index == index || other.track != track {
                        continue;
                    }
                    let other_start = positions[other_index];
                    let other_end = other_start + (other.end - other.start);
                    ensure!(
                        other_end <= position || other_start >= end,
                        "Ripple trim crosses another clip on the same track"
                    );
                }
                for (other_index, other) in clips.iter_mut().enumerate() {
                    if other.track == track && other.timeline_start.is_none() {
                        other.timeline_start = Some(positions[other_index]);
                    }
                }
                let amount = if trim_before { at - position } else { end - at };
                let clip = &mut clips[index];
                if trim_before {
                    clip.start += amount;
                } else {
                    clip.end -= amount;
                }
                for (other_index, other) in clips.iter_mut().enumerate() {
                    if other_index != index && other.track == track && positions[other_index] >= end
                    {
                        other.timeline_start = Some(positions[other_index] - amount);
                    }
                }
            }
            Command::Roll { left, right, at } => {
                ensure!(left != right, "Rolling edit needs two different clips");
                let before = clips
                    .get(left)
                    .ok_or_else(|| anyhow::anyhow!("Missing left clip"))?;
                let after = clips
                    .get(right)
                    .ok_or_else(|| anyhow::anyhow!("Missing right clip"))?;
                ensure!(
                    before.track == after.track,
                    "Rolling clips must share a track"
                );
                let track = before.track;
                let left_start = positions[left];
                let boundary = left_start
                    .checked_add(before.end - before.start)
                    .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                ensure!(boundary == positions[right], "Rolling clips must touch");
                let right_end = positions[right]
                    .checked_add(after.end - after.start)
                    .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                ensure!(
                    left_start < at && at < right_end,
                    "Rolling boundary leaves the pair"
                );
                let delta = at as i128 - boundary as i128;
                let left_source_end = before.end as i128 + delta;
                let right_source_start = after.start as i128 + delta;
                ensure!(
                    left_source_end > before.start as i128
                        && left_source_end <= before.duration as i128
                        && right_source_start >= 0
                        && right_source_start < after.end as i128,
                    "Rolling boundary exceeds available source media"
                );
                for (index, other) in clips.iter().enumerate() {
                    if index == left || index == right || other.track != track {
                        continue;
                    }
                    let start = positions[index];
                    let end = start
                        .checked_add(other.end - other.start)
                        .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                    ensure!(
                        end <= left_start || start >= right_end,
                        "Rolling pair overlaps another clip on the same track"
                    );
                }
                for (index, clip) in clips.iter_mut().enumerate() {
                    if clip.track == track && clip.timeline_start.is_none() {
                        clip.timeline_start = Some(positions[index]);
                    }
                }
                clips[left].end = left_source_end as u64;
                clips[right].start = right_source_start as u64;
                clips[right].timeline_start = Some(at);
            }
            Command::Slip { index, start } => {
                let clip = clips
                    .get_mut(index)
                    .ok_or_else(|| anyhow::anyhow!("Missing clip"))?;
                let length = clip.end - clip.start;
                let end = start
                    .checked_add(length)
                    .ok_or_else(|| anyhow::anyhow!("Source range overflow"))?;
                ensure!(end <= clip.duration, "Slip exceeds available source media");
                clip.start = start;
                clip.end = end;
            }
            Command::Slide {
                left,
                middle,
                right,
                start,
            } => {
                ensure!(
                    left != middle && middle != right && left != right,
                    "Slide needs three different clips"
                );
                let before = clips
                    .get(left)
                    .ok_or_else(|| anyhow::anyhow!("Missing left clip"))?;
                let center = clips
                    .get(middle)
                    .ok_or_else(|| anyhow::anyhow!("Missing middle clip"))?;
                let after = clips
                    .get(right)
                    .ok_or_else(|| anyhow::anyhow!("Missing right clip"))?;
                ensure!(
                    before.track == center.track && center.track == after.track,
                    "Sliding clips must share a track"
                );
                let track = center.track;
                let left_start = positions[left];
                let middle_start = positions[middle];
                let right_start = positions[right];
                ensure!(
                    left_start
                        .checked_add(before.end - before.start)
                        .is_some_and(|end| end == middle_start)
                        && middle_start
                            .checked_add(center.end - center.start)
                            .is_some_and(|end| end == right_start),
                    "Sliding clips must touch on both sides"
                );
                let right_end = right_start
                    .checked_add(after.end - after.start)
                    .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                let delta = start as i128 - middle_start as i128;
                let left_source_end = before.end as i128 + delta;
                let right_source_start = after.start as i128 + delta;
                ensure!(
                    left_source_end > before.start as i128
                        && left_source_end <= before.duration as i128
                        && right_source_start >= 0
                        && right_source_start < after.end as i128,
                    "Slide exceeds available source media"
                );
                let new_right_start = start
                    .checked_add(center.end - center.start)
                    .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                ensure!(
                    left_start < start && new_right_start < right_end,
                    "Slide leaves the three-clip range"
                );
                for (index, other) in clips.iter().enumerate() {
                    if index == left || index == middle || index == right || other.track != track {
                        continue;
                    }
                    let other_start = positions[index];
                    let other_end = other_start
                        .checked_add(other.end - other.start)
                        .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
                    ensure!(
                        other_end <= left_start || other_start >= right_end,
                        "Sliding group overlaps another clip on the same track"
                    );
                }
                for (index, clip) in clips.iter_mut().enumerate() {
                    if clip.track == track && clip.timeline_start.is_none() {
                        clip.timeline_start = Some(positions[index]);
                    }
                }
                clips[left].end = left_source_end as u64;
                clips[middle].timeline_start = Some(start);
                clips[right].start = right_source_start as u64;
                clips[right].timeline_start = Some(new_right_start);
            }
            Command::SetTrackState { track, state } => {
                let slot = next
                    .tracks
                    .get_mut(usize::from(track))
                    .ok_or_else(|| anyhow::anyhow!("Timeline supports tracks V1 through V8"))?;
                *slot = state;
            }
            Command::SetAudioTrackState { track, state } => {
                ensure!(
                    self.clips.iter().any(|clip| clip.audio.len() > track),
                    "Audio track A{} is unavailable",
                    track + 1
                );
                next.audio_tracks
                    .resize(track + 1, AudioTrackState::default());
                next.audio_tracks[track] = state;
                while next.audio_tracks.last() == Some(&AudioTrackState::default()) {
                    next.audio_tracks.pop();
                }
            }
        }
        next.validate()?;
        for (track, state) in self.tracks.iter().enumerate() {
            if !state.locked {
                continue;
            }
            let original = self
                .clips
                .iter()
                .filter(|clip| usize::from(clip.track) == track);
            let changed = next
                .clips
                .iter()
                .filter(|clip| usize::from(clip.track) == track);
            ensure!(
                original.eq(changed),
                "Track V{} is locked. Unlock it before editing.",
                track + 1
            );
        }
        Ok(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn captions_use_precise_time_and_survive_slice_and_edits() -> Result<()> {
        let old: Project = serde_json::from_str(r#"{"version":1,"clips":[]}"#)?;
        assert!(old.captions.is_empty());
        let first = Caption {
            at: 500_000_000,
            end: 1_500_000_000,
            text: "첫 자막".into(),
        };
        let project = old.apply(Command::AddCaption(first.clone()))?;
        assert_eq!(project.duration(), 1_500_000_000);
        assert_eq!(
            project.interval(1_000_000_000, 1_500_000_000)?.captions,
            [Caption {
                at: 0,
                end: 500_000_000,
                text: first.text.clone()
            }]
        );
        assert!(project.apply(Command::AddCaption(first.clone())).is_err());
        assert_eq!(project.captions, std::slice::from_ref(&first));
        let replacement = Caption {
            at: 600_000_000,
            end: 2_000_000_000,
            text: "수정".into(),
        };
        let project = project.apply(Command::UpdateCaption {
            from: first.at,
            caption: replacement.clone(),
        })?;
        assert_eq!(project.captions, std::slice::from_ref(&replacement));
        assert_eq!(project.duration(), 2_000_000_000);
        let project = project.apply(Command::RemoveCaption { at: replacement.at })?;
        assert!(project.captions.is_empty());
        assert_eq!(project.duration(), 0);
        Ok(())
    }
    #[test]
    fn overlapping_captions_use_the_latest_end_for_project_duration() -> Result<()> {
        let project = Project::default()
            .apply(Command::AddCaption(Caption {
                at: 0,
                end: 4_000_000_000,
                text: "긴 자막".into(),
            }))?
            .apply(Command::AddCaption(Caption {
                at: 1_000_000_000,
                end: 2_000_000_000,
                text: "짧은 자막".into(),
            }))?;
        assert_eq!(project.duration(), 4_000_000_000);
        assert_eq!(
            project.interval(0, 4_000_000_000)?.captions,
            [
                Caption {
                    at: 0,
                    end: 1_000_000_000,
                    text: "긴 자막".into(),
                },
                Caption {
                    at: 1_000_000_000,
                    end: 2_000_000_000,
                    text: "긴 자막\n짧은 자막".into(),
                },
                Caption {
                    at: 2_000_000_000,
                    end: 4_000_000_000,
                    text: "긴 자막".into(),
                },
            ]
        );
        assert_eq!(
            project.interval(1_500_000_000, 1_600_000_000)?.captions,
            [Caption {
                at: 0,
                end: 100_000_000,
                text: "긴 자막\n짧은 자막".into(),
            }]
        );
        assert_eq!(
            project
                .interval(3_000_000_000, 4_000_000_000)?
                .captions
                .len(),
            1
        );
        let restored: Project = serde_json::from_slice(&serde_json::to_vec(&project)?)?;
        assert_eq!(restored.duration(), 4_000_000_000);
        Ok(())
    }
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
            timeline_start: None,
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
        assert_eq!(copied.clips[1].start, copied.clips[0].start);
        assert_eq!(copied.clips[1].end, copied.clips[0].end);
        assert_eq!(copied.clip_start(1), Some(10));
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
            timeline_start: None,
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

    #[test]
    fn positioned_clips_keep_gaps_and_old_projects_stay_sequential() -> Result<()> {
        let make = |timeline_start| Clip {
            timeline_start,
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start: 0,
            end: 2_000_000_000,
            duration: 2_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project::default()
            .apply(Command::Append(make(None)))?
            .apply(Command::Append(make(Some(5_000_000_000))))?;
        assert_eq!(project.clip_start(0), Some(0));
        assert_eq!(project.clip_start(1), Some(5_000_000_000));
        assert_eq!(project.duration(), 7_000_000_000);
        assert_eq!(project.locate(3_000_000_000), None);
        assert_eq!(project.locate(5_500_000_000), Some((1, 500_000_000)));
        let saved = serde_json::to_vec(&project)?;
        let reopened: Project = serde_json::from_slice(&saved)?;
        assert_eq!(reopened, project);
        let slice = project.interval(1_000_000_000, 6_000_000_000)?;
        assert_eq!(slice.duration(), 5_000_000_000);
        assert_eq!(slice.clip_start(0), Some(0));
        assert_eq!(slice.clip_start(1), Some(4_000_000_000));
        let split = project.apply(Command::Split {
            index: 0,
            at: 1_000_000_000,
        })?;
        assert_eq!(split.clip_start(0), Some(0));
        assert_eq!(split.clip_start(2), Some(5_000_000_000));
        let duplicate = project.apply(Command::Duplicate(0))?;
        assert_eq!(duplicate.clip_start(1), Some(2_000_000_000));
        Ok(())
    }

    #[test]
    fn trims_keep_other_clips_at_their_original_positions() -> Result<()> {
        let make = || Clip {
            timeline_start: None,
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start: 0,
            end: 2_000_000_000,
            duration: 2_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project::default()
            .apply(Command::Append(make()))?
            .apply(Command::Append(make()))?;
        let trimmed = project.apply(Command::Trim {
            index: 0,
            start: 0,
            end: 1_500_000_000,
            timeline_start: 0,
        })?;
        assert_eq!(trimmed.clip_start(1), Some(2_000_000_000));
        assert_eq!(trimmed.locate(1_750_000_000), None);
        let moved_in = project.apply(Command::Trim {
            index: 0,
            start: 500_000_000,
            end: 2_000_000_000,
            timeline_start: 500_000_000,
        })?;
        assert_eq!(moved_in.clip_start(0), Some(500_000_000));
        assert_eq!(moved_in.clip_start(1), Some(2_000_000_000));
        Ok(())
    }

    #[test]
    fn multi_clip_place_duplicate_and_remove_are_atomic() -> Result<()> {
        let make = |track, timeline_start, len| Clip {
            timeline_start: Some(timeline_start),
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
            .apply(Command::Append(make(0, 0, 2_000_000_000)))?
            .apply(Command::Append(make(1, 0, 1_000_000_000)))?
            .apply(Command::Append(make(0, 4_000_000_000, 1_000_000_000)))?;
        let moved = project.apply(Command::PlaceMany(vec![
            (0, 2, 5_000_000_000),
            (1, 3, 5_000_000_000),
        ]))?;
        assert_eq!(
            (moved.clips[0].track, moved.clip_start(0)),
            (2, Some(5_000_000_000))
        );
        assert_eq!(
            (moved.clips[1].track, moved.clip_start(1)),
            (3, Some(5_000_000_000))
        );
        let copied = moved.apply(Command::DuplicateMany(vec![1, 0]))?;
        assert_eq!(copied.clip_start(3), Some(7_000_000_000));
        assert_eq!(copied.clip_start(4), Some(7_000_000_000));
        assert_eq!((copied.clips[3].track, copied.clips[4].track), (2, 3));
        let removed = copied.apply(Command::RemoveMany(vec![3, 1]))?;
        assert_eq!(removed.clips.len(), 3);
        assert_eq!(removed.clip_start(0), Some(5_000_000_000));
        assert_eq!(removed.clip_start(1), Some(4_000_000_000));
        assert!(project.apply(Command::PlaceMany(vec![(0, 8, 0)])).is_err());
        let adjusted = project.apply(Command::AdjustMany(vec![
            (
                0,
                Adjust {
                    mute: true,
                    ..Default::default()
                },
            ),
            (
                1,
                Adjust {
                    rotation: 90,
                    ..Default::default()
                },
            ),
        ]))?;
        assert!(adjusted.clips[0].adjust.mute);
        assert_eq!(adjusted.clips[1].adjust.rotation, 90);
        assert!(
            project
                .apply(Command::AdjustMany(vec![(99, Adjust::default())]))
                .is_err()
        );
        let pasted = project.apply(Command::PasteMany {
            clips: vec![
                make(2, 10_000_000_000, 2_000_000_000),
                make(3, 12_000_000_000, 1_000_000_000),
            ],
            start: 7_000_000_000,
        })?;
        assert_eq!(pasted.clip_start(3), Some(7_000_000_000));
        assert_eq!(pasted.clip_start(4), Some(9_000_000_000));
        assert_eq!((pasted.clips[3].track, pasted.clips[4].track), (2, 3));
        assert!(project.apply(Command::RemoveMany(vec![0, 99])).is_err());
        assert_eq!(project.clips.len(), 3);
        Ok(())
    }

    #[test]
    fn ripple_remove_closes_only_affected_tracks_and_rejects_overlap() -> Result<()> {
        let make = |track, start, len| Clip {
            timeline_start: Some(start),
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
            .apply(Command::Append(make(0, 0, 1_000_000_000)))?
            .apply(Command::Append(make(0, 3_000_000_000, 1_000_000_000)))?
            .apply(Command::Append(make(1, 3_000_000_000, 1_000_000_000)))?;
        let removed = project.apply(Command::RippleRemove(vec![0]))?;
        assert_eq!(removed.clip_start(0), Some(2_000_000_000));
        assert_eq!(removed.clip_start(1), Some(3_000_000_000));
        assert_eq!(removed.duration(), 4_000_000_000);
        let overlapping = Project::default()
            .apply(Command::Append(make(0, 0, 2_000_000_000)))?
            .apply(Command::Append(make(0, 1_000_000_000, 2_000_000_000)))?;
        assert!(overlapping.apply(Command::RippleRemove(vec![0])).is_err());
        assert_eq!(overlapping.clips.len(), 2);
        Ok(())
    }

    #[test]
    fn split_all_uses_timeline_time_across_tracks_and_gaps() -> Result<()> {
        let make = |track, timeline_start, length| Clip {
            timeline_start: Some(timeline_start),
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start: 0,
            end: length,
            duration: length,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let p = Project::default()
            .apply(Command::Append(make(0, 0, 3_000_000_000)))?
            .apply(Command::Append(make(1, 1_000_000_000, 3_000_000_000)))?
            .apply(Command::Append(make(2, 4_000_000_000, 1_000_000_000)))?;
        let split = p.apply(Command::SplitAllAt { at: 2_000_000_000 })?;
        assert_eq!(split.clips.len(), 5);
        assert_eq!(
            split.clip_starts(),
            [
                0,
                2_000_000_000,
                1_000_000_000,
                2_000_000_000,
                4_000_000_000
            ]
        );
        assert_eq!(
            (split.clips[1].start, split.clips[3].start),
            (2_000_000_000, 1_000_000_000)
        );
        assert_eq!(split.duration(), p.duration());
        assert!(p.apply(Command::SplitAllAt { at: 0 }).is_err());
        Ok(())
    }

    #[test]
    fn ripple_trim_uses_source_time_and_shifts_only_following_lane_clips() -> Result<()> {
        let make = |track, timeline_start, length| Clip {
            timeline_start: Some(timeline_start),
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start: 0,
            end: length,
            duration: length,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let p = Project::default()
            .apply(Command::Append(make(0, 2_000_000_000, 3_000_000_000)))?
            .apply(Command::Append(make(0, 7_000_000_000, 2_000_000_000)))?
            .apply(Command::Append(make(1, 7_000_000_000, 1_000_000_000)))?;
        let left = p.apply(Command::RippleTrim {
            index: 0,
            at: 3_000_000_000,
            trim_before: true,
        })?;
        assert_eq!(
            (left.clips[0].start, left.clips[0].end),
            (1_000_000_000, 3_000_000_000)
        );
        assert_eq!(
            left.clip_starts(),
            [2_000_000_000, 6_000_000_000, 7_000_000_000]
        );
        let right = p.apply(Command::RippleTrim {
            index: 0,
            at: 3_000_000_000,
            trim_before: false,
        })?;
        assert_eq!(
            (right.clips[0].start, right.clips[0].end),
            (0, 1_000_000_000)
        );
        assert_eq!(
            right.clip_starts(),
            [2_000_000_000, 5_000_000_000, 7_000_000_000]
        );
        assert!(
            p.apply(Command::RippleTrim {
                index: 0,
                at: 2_000_000_000,
                trim_before: true
            })
            .is_err()
        );
        let overlapping = p.apply(Command::Append(make(0, 3_000_000_000, 1_000_000_000)))?;
        assert!(
            overlapping
                .apply(Command::RippleTrim {
                    index: 0,
                    at: 3_000_000_000,
                    trim_before: true
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn rolling_edit_moves_only_the_shared_boundary_and_preserves_legacy_positions() -> Result<()> {
        let make = |track, start, end, duration| Clip {
            timeline_start: None,
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start,
            end,
            duration,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let p = Project::default()
            .apply(Command::Append(make(0, 1, 4, 6)))?
            .apply(Command::Append(make(0, 2, 5, 7)))?
            .apply(Command::Append(make(0, 0, 2, 2)))?
            .apply(Command::Append(make(1, 0, 8, 8)))?;
        let forward = p.apply(Command::Roll {
            left: 0,
            right: 1,
            at: 4,
        })?;
        assert_eq!(forward.clip_starts(), [0, 4, 6, 0]);
        assert_eq!((forward.clips[0].end, forward.clips[1].start), (5, 3));
        assert_eq!(forward.duration(), p.duration());
        assert_eq!(forward.clips[3].start, 0);

        let backward = p.apply(Command::Roll {
            left: 0,
            right: 1,
            at: 2,
        })?;
        assert_eq!(backward.clip_starts(), [0, 2, 6, 0]);
        assert_eq!((backward.clips[0].end, backward.clips[1].start), (3, 1));
        assert!(
            p.apply(Command::Roll {
                left: 0,
                right: 1,
                at: 0
            })
            .is_err()
        );
        assert!(
            p.apply(Command::Roll {
                left: 0,
                right: 1,
                at: 6
            })
            .is_err()
        );
        assert!(
            p.apply(Command::Roll {
                left: 0,
                right: 3,
                at: 4
            })
            .is_err()
        );
        assert!(
            p.apply(Command::Roll {
                left: 0,
                right: 2,
                at: 4
            })
            .is_err()
        );
        let overlapping = p.apply(Command::Append(Clip {
            timeline_start: Some(2),
            ..make(0, 0, 1, 1)
        }))?;
        assert!(
            overlapping
                .apply(Command::Roll {
                    left: 0,
                    right: 1,
                    at: 4
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn slipping_changes_source_without_moving_timeline_or_other_clips() -> Result<()> {
        let make = |timeline_start, start, end, duration| Clip {
            timeline_start,
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start,
            end,
            duration,
            codec: "fixture".into(),
            audio: vec!["Mic".into()],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project::default()
            .apply(Command::Append(make(None, 0, 3, 6)))?
            .apply(Command::Append(make(None, 1, 3, 5)))?
            .apply(Command::Append(make(Some(8), 0, 1, 1)))?;
        let original_positions = project.clip_starts();
        let slipped = project.apply(Command::Slip { index: 0, start: 2 })?;
        assert_eq!((slipped.clips[0].start, slipped.clips[0].end), (2, 5));
        assert_eq!(slipped.clip_starts(), original_positions);
        assert_eq!(slipped.duration(), project.duration());
        assert_eq!(slipped.clips[1], project.clips[1]);
        assert_eq!(slipped.clips[0].audio, ["Mic"]);
        assert!(project.apply(Command::Slip { index: 0, start: 4 }).is_err());
        assert!(project.apply(Command::Slip { index: 3, start: 0 }).is_err());
        Ok(())
    }

    #[test]
    fn sliding_moves_middle_and_trims_neighbors_without_moving_outer_edges() -> Result<()> {
        let make = |track, timeline_start, start, end, duration| Clip {
            timeline_start,
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start,
            end,
            duration,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project::default()
            .apply(Command::Append(make(0, None, 1, 4, 6)))?
            .apply(Command::Append(make(0, None, 0, 2, 2)))?
            .apply(Command::Append(make(0, None, 2, 5, 7)))?
            .apply(Command::Append(make(0, None, 0, 1, 1)))?
            .apply(Command::Append(make(1, Some(2), 0, 2, 2)))?;
        let right = project.apply(Command::Slide {
            left: 0,
            middle: 1,
            right: 2,
            start: 4,
        })?;
        assert_eq!(right.clip_starts(), [0, 4, 6, 8, 2]);
        assert_eq!((right.clips[0].end, right.clips[2].start), (5, 3));
        assert_eq!((right.clips[1].start, right.clips[1].end), (0, 2));
        assert_eq!(right.duration(), project.duration());
        assert_eq!(right.clips[4], project.clips[4]);

        let left = project.apply(Command::Slide {
            left: 0,
            middle: 1,
            right: 2,
            start: 2,
        })?;
        assert_eq!(left.clip_starts(), [0, 2, 4, 8, 2]);
        assert_eq!((left.clips[0].end, left.clips[2].start), (3, 1));
        for (a, b, c, start) in [(0, 1, 2, 0), (0, 1, 2, 6), (0, 4, 2, 4), (0, 1, 3, 4)] {
            assert!(
                project
                    .apply(Command::Slide {
                        left: a,
                        middle: b,
                        right: c,
                        start,
                    })
                    .is_err()
            );
        }
        let overlap = project.apply(Command::Append(make(0, Some(1), 0, 1, 1)))?;
        assert!(
            overlap
                .apply(Command::Slide {
                    left: 0,
                    middle: 1,
                    right: 2,
                    start: 4,
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn track_state_survives_legacy_projects_and_blocks_clip_edits() -> Result<()> {
        let legacy = serde_json::json!({"version": 1, "clips": []});
        let old: Project = serde_json::from_value(legacy)?;
        assert!(
            old.tracks
                .iter()
                .all(|state| *state == TrackState::default())
        );
        assert!(
            !serde_json::to_value(&old)?
                .as_object()
                .unwrap()
                .contains_key("tracks")
        );
        let make = |track| Clip {
            timeline_start: Some(0),
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start: 0,
            end: 1_000_000_000,
            duration: 2_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = old
            .apply(Command::Append(make(0)))?
            .apply(Command::Append(make(1)))?
            .apply(Command::SetTrackState {
                track: 0,
                state: TrackState {
                    locked: true,
                    visible: true,
                },
            })?;
        assert!(project.track_locked(0));
        assert_eq!(project.locate(0), Some((1, 0)));
        assert!(project.apply(Command::Remove(0)).is_err());
        assert!(project.apply(Command::Append(make(0))).is_err());
        assert!(
            project
                .apply(Command::Place {
                    index: 1,
                    track: 0,
                    start: 0
                })
                .is_err()
        );
        assert!(
            project
                .apply(Command::Slip {
                    index: 0,
                    start: 100
                })
                .is_err()
        );
        let other = project.apply(Command::Slip {
            index: 1,
            start: 100,
        })?;
        assert_eq!(other.clips[1].start, 100);
        let unlocked = project.apply(Command::SetTrackState {
            track: 0,
            state: TrackState::default(),
        })?;
        assert!(
            unlocked
                .apply(Command::Slip {
                    index: 0,
                    start: 100
                })
                .is_ok()
        );
        assert!(
            project
                .apply(Command::SetTrackState {
                    track: 8,
                    state: TrackState::default()
                })
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn hidden_video_lane_is_skipped_but_keeps_timeline_and_interval_state() -> Result<()> {
        let make = |track| Clip {
            timeline_start: Some(0),
            track,
            kind: MediaKind::Video,
            path: std::env::current_exe().expect("test executable path"),
            start: 0,
            end: 2_000_000_000,
            duration: 2_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = Project::default()
            .apply(Command::Append(make(0)))?
            .apply(Command::Append(make(1)))?
            .apply(Command::SetTrackState {
                track: 1,
                state: TrackState {
                    locked: false,
                    visible: false,
                },
            })?;
        assert!(!project.track_visible(1));
        assert_eq!(project.locate(500_000_000), Some((0, 500_000_000)));
        assert_eq!(project.duration(), 2_000_000_000);
        let portion = project.interval(500_000_000, 1_500_000_000)?;
        assert!(!portion.track_visible(1));
        assert_eq!(portion.locate(0), Some((0, 500_000_000)));
        let restored: Project = serde_json::from_slice(&serde_json::to_vec(&project)?)?;
        assert_eq!(restored, project);
        Ok(())
    }

    #[test]
    fn audio_bus_mute_and_solo_survive_project_round_trip() -> Result<()> {
        let legacy: Project = serde_json::from_value(serde_json::json!({
            "version": 1,
            "clips": []
        }))?;
        assert!(legacy.audio_tracks.is_empty());
        let clip = Clip {
            timeline_start: Some(0),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe()?,
            start: 0,
            end: 1_000_000_000,
            duration: 1_000_000_000,
            codec: "fixture".into(),
            audio: vec!["Mix".into(), "Mic".into()],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = legacy.apply(Command::Append(clip))?;
        assert!(
            project
                .apply(Command::SetAudioTrackState {
                    track: 2,
                    state: AudioTrackState {
                        mute: true,
                        solo: false
                    }
                })
                .is_err()
        );
        let muted = project.apply(Command::SetAudioTrackState {
            track: 0,
            state: AudioTrackState {
                mute: true,
                solo: false,
            },
        })?;
        assert!(muted.audio_track_muted(0));
        assert!(!muted.audio_track_muted(1));
        let soloed = muted.apply(Command::SetAudioTrackState {
            track: 1,
            state: AudioTrackState {
                mute: false,
                solo: true,
            },
        })?;
        assert!(soloed.audio_track_muted(0));
        assert!(!soloed.audio_track_muted(1));
        let interval = soloed.interval(100_000_000, 900_000_000)?;
        assert_eq!(interval.audio_tracks, soloed.audio_tracks);
        let restored: Project = serde_json::from_slice(&serde_json::to_vec(&soloed)?)?;
        assert_eq!(restored, soloed);
        Ok(())
    }

    #[test]
    fn markers_edit_round_trip_and_legacy_projects() -> Result<()> {
        let legacy: Project = serde_json::from_value(serde_json::json!({
            "version": 1,
            "clips": []
        }))?;
        legacy.validate()?;
        assert!(legacy.markers.is_empty());
        assert!(serde_json::to_value(&legacy)?.get("markers").is_none());
        let clip = Clip {
            timeline_start: Some(0),
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_exe()?,
            start: 0,
            end: 3_000_000_000,
            duration: 3_000_000_000,
            codec: "fixture".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let project = legacy
            .apply(Command::Append(clip))?
            .apply(Command::AddMarker {
                at: 2_000_000_000,
                label: "끝 검토".into(),
            })?
            .apply(Command::AddMarker {
                at: 500_000_000,
                label: "시작".into(),
            })?;
        assert_eq!(project.markers[0].at, 500_000_000);
        assert_eq!(project.markers[1].at, 2_000_000_000);
        assert_eq!(project.duration(), 3_000_000_000);
        assert!(
            project
                .apply(Command::AddMarker {
                    at: 500_000_000,
                    label: "중복".into()
                })
                .is_err()
        );
        assert!(
            project
                .apply(Command::RenameMarker {
                    at: 500_000_000,
                    label: " 줄바꿈\n".into()
                })
                .is_err()
        );
        assert!(
            project
                .apply(Command::MoveMarker {
                    from: 500_000_000,
                    to: 2_000_000_000,
                })
                .is_err()
        );
        let moved = project
            .apply(Command::MoveMarker {
                from: 2_000_000_000,
                to: 1_500_000_000,
            })?
            .apply(Command::RenameMarker {
                at: 1_500_000_000,
                label: "중간 검토".into(),
            })?;
        let slice = moved.interval(1_000_000_000, 2_000_000_000)?;
        assert_eq!(
            slice.markers,
            vec![Marker {
                at: 500_000_000,
                label: "중간 검토".into()
            }]
        );
        let restored: Project = serde_json::from_slice(&serde_json::to_vec(&moved)?)?;
        assert_eq!(restored, moved);
        assert_eq!(
            moved
                .apply(Command::RemoveMarker { at: 500_000_000 })?
                .markers
                .len(),
            1
        );
        Ok(())
    }
}

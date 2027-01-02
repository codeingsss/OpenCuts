//! Stable names and JSON envelopes for project edits. The existing `Command`
//! serialization remains unchanged so older CLI calls and project integrations work.
use crate::Command;
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// Public metadata for one project edit. `payload` describes the JSON value of
/// the existing externally tagged serde variant, not a new project file format.
#[derive(Clone, Copy, Debug, Serialize)]
pub struct CommandSpec {
    pub id: &'static str,
    pub serde_variant: &'static str,
    pub payload: &'static str,
}

/// A command requested by a CLI, script or future agent. Invalid IDs and
/// malformed arguments fail before any project snapshot is changed.
#[derive(Debug, Serialize, Deserialize)]
pub struct CommandRequest {
    pub id: String,
    pub args: Value,
}

const SPECS: [CommandSpec; 32] = [
    CommandSpec {
        id: "clip.append",
        serde_variant: "Append",
        payload: "Clip",
    },
    CommandSpec {
        id: "marker.add",
        serde_variant: "AddMarker",
        payload: "{at: nanoseconds, label: string}",
    },
    CommandSpec {
        id: "marker.move",
        serde_variant: "MoveMarker",
        payload: "{from: nanoseconds, to: nanoseconds}",
    },
    CommandSpec {
        id: "marker.rename",
        serde_variant: "RenameMarker",
        payload: "{at: nanoseconds, label: string}",
    },
    CommandSpec {
        id: "marker.remove",
        serde_variant: "RemoveMarker",
        payload: "{at: nanoseconds}",
    },
    CommandSpec {
        id: "caption.add",
        serde_variant: "AddCaption",
        payload: "Caption",
    },
    CommandSpec {
        id: "caption.update",
        serde_variant: "UpdateCaption",
        payload: "{from: nanoseconds, caption: Caption}",
    },
    CommandSpec {
        id: "caption.remove",
        serde_variant: "RemoveCaption",
        payload: "{at: nanoseconds}",
    },
    CommandSpec {
        id: "caption.add_many",
        serde_variant: "AddCaptions",
        payload: "[Caption, ...]",
    },
    CommandSpec {
        id: "clip.remove",
        serde_variant: "Remove",
        payload: "index",
    },
    CommandSpec {
        id: "clip.remove_many",
        serde_variant: "RemoveMany",
        payload: "[index, ...]",
    },
    CommandSpec {
        id: "clip.ripple_remove",
        serde_variant: "RippleRemove",
        payload: "[index, ...]",
    },
    CommandSpec {
        id: "clip.adjust",
        serde_variant: "Adjust",
        payload: "{index, value: Adjust}",
    },
    CommandSpec {
        id: "clip.adjust_many",
        serde_variant: "AdjustMany",
        payload: "[[index, Adjust], ...]",
    },
    CommandSpec {
        id: "audio.adjust",
        serde_variant: "AudioAdjust",
        payload: "{index, track, value: AudioEdit}",
    },
    CommandSpec {
        id: "clip.assign_track",
        serde_variant: "AssignTrack",
        payload: "{index, track}",
    },
    CommandSpec {
        id: "clip.place",
        serde_variant: "Place",
        payload: "{index, track, start: nanoseconds}",
    },
    CommandSpec {
        id: "clip.place_many",
        serde_variant: "PlaceMany",
        payload: "[[index, track, start], ...]",
    },
    CommandSpec {
        id: "clip.move",
        serde_variant: "Move",
        payload: "{index, to}",
    },
    CommandSpec {
        id: "clip.duplicate",
        serde_variant: "Duplicate",
        payload: "index",
    },
    CommandSpec {
        id: "clip.duplicate_many",
        serde_variant: "DuplicateMany",
        payload: "[index, ...]",
    },
    CommandSpec {
        id: "clip.paste_many",
        serde_variant: "PasteMany",
        payload: "{clips: [Clip, ...], start: nanoseconds}",
    },
    CommandSpec {
        id: "clip.relink",
        serde_variant: "Relink",
        payload: "{index, source: Clip}",
    },
    CommandSpec {
        id: "clip.trim",
        serde_variant: "Trim",
        payload: "{index, start, end, timeline_start: nanoseconds}",
    },
    CommandSpec {
        id: "clip.split",
        serde_variant: "Split",
        payload: "{index, at: nanoseconds}",
    },
    CommandSpec {
        id: "clip.split_all_at",
        serde_variant: "SplitAllAt",
        payload: "{at: nanoseconds}",
    },
    CommandSpec {
        id: "clip.ripple_trim",
        serde_variant: "RippleTrim",
        payload: "{index, at: nanoseconds, trim_before: bool}",
    },
    CommandSpec {
        id: "clip.roll",
        serde_variant: "Roll",
        payload: "{left, right, at: nanoseconds}",
    },
    CommandSpec {
        id: "clip.slip",
        serde_variant: "Slip",
        payload: "{index, start: nanoseconds}",
    },
    CommandSpec {
        id: "clip.slide",
        serde_variant: "Slide",
        payload: "{left, middle, right, start: nanoseconds}",
    },
    CommandSpec {
        id: "track.set_state",
        serde_variant: "SetTrackState",
        payload: "{track, state: TrackState}",
    },
    CommandSpec {
        id: "audio_track.set_state",
        serde_variant: "SetAudioTrackState",
        payload: "{track, state: AudioTrackState}",
    },
];

impl CommandSpec {
    /// All currently executable project edits. IDs are stable API names.
    pub fn all() -> &'static [Self] {
        &SPECS
    }

    /// Look up an edit by its stable ID.
    pub fn by_id(id: &str) -> Option<&'static Self> {
        SPECS.iter().find(|spec| spec.id == id)
    }
}

impl Command {
    /// Metadata for this typed edit, shared with the CLI command catalog.
    pub fn spec(&self) -> &'static CommandSpec {
        let index = match self {
            Self::Append(_) => 0,
            Self::AddMarker { .. } => 1,
            Self::MoveMarker { .. } => 2,
            Self::RenameMarker { .. } => 3,
            Self::RemoveMarker { .. } => 4,
            Self::AddCaption(_) => 5,
            Self::UpdateCaption { .. } => 6,
            Self::RemoveCaption { .. } => 7,
            Self::AddCaptions(_) => 8,
            Self::Remove(_) => 9,
            Self::RemoveMany(_) => 10,
            Self::RippleRemove(_) => 11,
            Self::Adjust { .. } => 12,
            Self::AdjustMany(_) => 13,
            Self::AudioAdjust { .. } => 14,
            Self::AssignTrack { .. } => 15,
            Self::Place { .. } => 16,
            Self::PlaceMany(_) => 17,
            Self::Move { .. } => 18,
            Self::Duplicate(_) => 19,
            Self::DuplicateMany(_) => 20,
            Self::PasteMany { .. } => 21,
            Self::Relink { .. } => 22,
            Self::Trim { .. } => 23,
            Self::Split { .. } => 24,
            Self::SplitAllAt { .. } => 25,
            Self::RippleTrim { .. } => 26,
            Self::Roll { .. } => 27,
            Self::Slip { .. } => 28,
            Self::Slide { .. } => 29,
            Self::SetTrackState { .. } => 30,
            Self::SetAudioTrackState { .. } => 31,
        };
        &SPECS[index]
    }

    /// Wrap a typed command in a stable-ID request. Serialization can fail
    /// if an embedded value cannot be represented as JSON.
    pub fn into_request(self) -> Result<CommandRequest> {
        let spec = self.spec();
        let value = serde_json::to_value(self)?;
        let (variant, args) = value
            .as_object()
            .and_then(|object| object.iter().next())
            .context("Command has no JSON variant")?;
        ensure!(variant == spec.serde_variant, "Command catalog mismatch");
        Ok(CommandRequest {
            id: spec.id.into(),
            args: args.clone(),
        })
    }
}

impl CommandRequest {
    /// Parse the request into the same typed command used by the desktop editor.
    pub fn into_command(self) -> Result<Command> {
        let spec = CommandSpec::by_id(&self.id)
            .with_context(|| format!("Unknown command ID: {}", self.id))?;
        let mut outer = Map::new();
        outer.insert(spec.serde_variant.into(), self.args);
        serde_json::from_value(Value::Object(outer))
            .with_context(|| format!("Invalid arguments for {} ({})", spec.id, spec.payload))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Adjust, AudioEdit, AudioTrackState, Caption, Clip, MediaKind, TrackState};
    use std::collections::HashSet;

    #[test]
    fn catalog_ids_and_serde_variants_are_unique() {
        let mut ids = HashSet::new();
        let mut variants = HashSet::new();
        for spec in CommandSpec::all() {
            assert!(ids.insert(spec.id));
            assert!(variants.insert(spec.serde_variant));
            assert_eq!(
                CommandSpec::by_id(spec.id).map(|found| found.id),
                Some(spec.id)
            );
        }
    }

    #[test]
    fn request_round_trip_and_bad_input() -> Result<()> {
        let command = Command::AddMarker {
            at: 500,
            label: "cut".into(),
        };
        let request = command.into_request()?;
        assert_eq!(request.id, "marker.add");
        assert_eq!(request.args, serde_json::json!({"at":500,"label":"cut"}));
        assert_eq!(
            serde_json::to_value(request.into_command()?)?,
            serde_json::json!({"AddMarker":{"at":500,"label":"cut"}})
        );
        assert!(
            CommandRequest {
                id: "marker.absent".into(),
                args: Value::Null
            }
            .into_command()
            .is_err()
        );
        assert!(
            CommandRequest {
                id: "marker.add".into(),
                args: serde_json::json!({"at":"bad","label":"cut"})
            }
            .into_command()
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn every_registered_edit_matches_its_existing_json_variant() -> Result<()> {
        let clip = Clip {
            timeline_start: None,
            track: 0,
            kind: MediaKind::Video,
            path: std::env::current_dir()?.join("sample.mp4"),
            start: 0,
            end: 1,
            duration: 1,
            codec: "h264".into(),
            audio: vec![],
            audio_edits: vec![],
            adjust: Adjust::default(),
        };
        let caption = Caption {
            at: 0,
            end: 1,
            text: "text".into(),
        };
        let edits = vec![
            Command::Append(clip.clone()),
            Command::AddMarker {
                at: 0,
                label: "cut".into(),
            },
            Command::MoveMarker { from: 0, to: 1 },
            Command::RenameMarker {
                at: 0,
                label: "new".into(),
            },
            Command::RemoveMarker { at: 0 },
            Command::AddCaption(caption.clone()),
            Command::UpdateCaption {
                from: 0,
                caption: caption.clone(),
            },
            Command::RemoveCaption { at: 0 },
            Command::AddCaptions(vec![caption]),
            Command::Remove(0),
            Command::RemoveMany(vec![0]),
            Command::RippleRemove(vec![0]),
            Command::Adjust {
                index: 0,
                value: Adjust::default(),
            },
            Command::AdjustMany(vec![(0, Adjust::default())]),
            Command::AudioAdjust {
                index: 0,
                track: 0,
                value: AudioEdit::default(),
            },
            Command::AssignTrack { index: 0, track: 0 },
            Command::Place {
                index: 0,
                track: 0,
                start: 0,
            },
            Command::PlaceMany(vec![(0, 0, 0)]),
            Command::Move { index: 0, to: 1 },
            Command::Duplicate(0),
            Command::DuplicateMany(vec![0]),
            Command::PasteMany {
                clips: vec![clip.clone()],
                start: 0,
            },
            Command::Relink {
                index: 0,
                source: clip,
            },
            Command::Trim {
                index: 0,
                start: 0,
                end: 1,
                timeline_start: 0,
            },
            Command::Split { index: 0, at: 1 },
            Command::SplitAllAt { at: 1 },
            Command::RippleTrim {
                index: 0,
                at: 1,
                trim_before: true,
            },
            Command::Roll {
                left: 0,
                right: 1,
                at: 1,
            },
            Command::Slip { index: 0, start: 1 },
            Command::Slide {
                left: 0,
                middle: 1,
                right: 2,
                start: 1,
            },
            Command::SetTrackState {
                track: 0,
                state: TrackState::default(),
            },
            Command::SetAudioTrackState {
                track: 0,
                state: AudioTrackState::default(),
            },
        ];
        assert_eq!(edits.len(), CommandSpec::all().len());
        for edit in edits {
            let original = serde_json::to_value(&edit)?;
            let request = edit.into_request()?;
            assert!(CommandSpec::by_id(&request.id).is_some());
            assert_eq!(serde_json::to_value(request.into_command()?)?, original);
        }
        Ok(())
    }
}

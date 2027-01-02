//! Read-only, bounded inspection of CapCut draft structure. No media is opened
//! and paths, IDs, names, text, and effect parameters are never emitted.
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

const MAX_DRAFT_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Clone, Serialize)]
pub struct Summary {
    #[serde(skip)]
    project_id: Option<String>,
    format_version: u64,
    editor_version: Option<String>,
    duration_raw: u64,
    fps: Option<f64>,
    tracks: Vec<Track>,
    material_counts: BTreeMap<String, usize>,
    keyframe_counts: BTreeMap<String, usize>,
    #[serde(skip)]
    materials_by_id: BTreeMap<(String, String), Value>,
    #[serde(skip)]
    keyframe_groups: BTreeMap<String, Value>,
    #[serde(skip)]
    config_fields: BTreeMap<String, Value>,
}

#[derive(Clone, Serialize)]
struct Track {
    kind: String,
    segments: Vec<Segment>,
}

#[derive(Clone, PartialEq, Serialize)]
struct Segment {
    #[serde(skip)]
    id: Option<String>,
    #[serde(skip)]
    material_id: Option<String>,
    #[serde(skip)]
    reference_ids: Vec<Value>,
    #[serde(skip)]
    keyframe_ids: Vec<Value>,
    source: Range,
    target: Range,
    speed: Option<f64>,
    source_to_target_ratio: Option<f64>,
    render_index: Option<i64>,
    material_kind: Option<String>,
    referenced_material_kinds: Vec<String>,
    speed_material_matches: bool,
    extra_material_ref_count: usize,
    keyframe_ref_count: usize,
}

#[derive(Clone, PartialEq, Serialize)]
struct Range {
    start: u64,
    duration: u64,
}

#[derive(Serialize)]
pub struct Comparison {
    before_duration_raw: u64,
    after_duration_raw: u64,
    added_segments: Vec<ObservedSegment>,
    removed_segments: Vec<ObservedSegment>,
    changed_segments: Vec<SegmentChange>,
    material_count_delta: BTreeMap<String, i64>,
    keyframe_count_delta: BTreeMap<String, i64>,
    material_changes: BTreeMap<String, MaterialChanges>,
    changed_keyframe_groups: Vec<String>,
    changed_config_fields: Vec<String>,
}

#[derive(Default, Serialize)]
struct MaterialChanges {
    added: usize,
    removed: usize,
    modified: usize,
}

#[derive(Clone, PartialEq, Serialize)]
struct ObservedSegment {
    track_kind: String,
    segment: Segment,
}

#[derive(Serialize)]
struct SegmentChange {
    changed_fields: Vec<&'static str>,
    before: ObservedSegment,
    after: ObservedSegment,
}

impl Range {
    fn parse(value: &Value, field: &str) -> Result<Self> {
        Ok(Self {
            start: value["start"]
                .as_u64()
                .with_context(|| format!("Missing {field}.start"))?,
            duration: value["duration"]
                .as_u64()
                .with_context(|| format!("Missing {field}.duration"))?,
        })
    }
}

fn safe_label(input: &str) -> String {
    if input.len() <= 64
        && !input.is_empty()
        && input
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    {
        input.to_owned()
    } else {
        "other".into()
    }
}

fn resolved_material_kind(id: &str, kinds: &BTreeMap<&str, Vec<&str>>) -> Option<String> {
    kinds
        .get(id)
        .and_then(|matches| (matches.len() == 1).then(|| safe_label(matches[0])))
}

/// Inspect a user-owned `draft_content.json` without revealing media paths,
/// project names, IDs, text, or payloads. Raw times retain the draft's units;
/// the caller must not assume an undocumented unit or speed-curve formula.
/// Fails for files over 128 MiB, malformed JSON, or missing required timeline fields.
pub fn inspect(path: &Path) -> Result<Summary> {
    let file = fs::File::open(path).context("Cannot open CapCut draft")?;
    ensure!(
        file.metadata()?.len() <= MAX_DRAFT_BYTES,
        "CapCut draft exceeds 128 MiB"
    );
    let mut bytes = Vec::new();
    file.take(MAX_DRAFT_BYTES + 1).read_to_end(&mut bytes)?;
    ensure!(
        bytes.len() as u64 <= MAX_DRAFT_BYTES,
        "CapCut draft exceeds 128 MiB"
    );
    let draft: Value = serde_json::from_slice(&bytes).context("Invalid CapCut draft JSON")?;
    let tracks = draft["tracks"].as_array().context("Missing tracks array")?;
    let materials = draft["materials"]
        .as_object()
        .context("Missing materials object")?;
    let format_version = draft["version"].as_u64().context("Missing draft version")?;

    let mut material_counts = BTreeMap::new();
    let mut material_kinds = BTreeMap::<&str, Vec<&str>>::new();
    let mut materials_by_id = BTreeMap::new();
    for (kind, values) in materials {
        let items = values
            .as_array()
            .with_context(|| format!("Invalid materials.{} array", safe_label(kind)))?;
        *material_counts.entry(safe_label(kind)).or_insert(0) += items.len();
        for item in items {
            if let Some(id) = item["id"].as_str() {
                material_kinds.entry(id).or_default().push(kind);
                ensure!(
                    materials_by_id
                        .insert((kind.clone(), id.to_owned()), item.clone())
                        .is_none(),
                    "Duplicate material ID"
                );
            }
        }
    }

    let mut keyframe_counts = BTreeMap::new();
    let mut keyframe_groups = BTreeMap::new();
    if let Some(groups) = draft["keyframes"].as_object() {
        for (kind, value) in groups {
            let count = value
                .as_array()
                .with_context(|| format!("Invalid keyframes.{} array", safe_label(kind)))?
                .len();
            *keyframe_counts.entry(safe_label(kind)).or_insert(0) += count;
            keyframe_groups.insert(kind.clone(), value.clone());
        }
    }

    let mut parsed_tracks = Vec::with_capacity(tracks.len());
    for track in tracks {
        let kind = track["type"].as_str().context("Missing track type")?;
        let segments = track["segments"]
            .as_array()
            .context("Missing track segments")?;
        let mut parsed_segments = Vec::with_capacity(segments.len());
        for segment in segments {
            let source = Range::parse(&segment["source_timerange"], "source_timerange")?;
            let target = Range::parse(&segment["target_timerange"], "target_timerange")?;
            let speed = segment["speed"].as_f64();
            let source_to_target_ratio =
                (target.duration > 0).then(|| source.duration as f64 / target.duration as f64);
            let refs = segment["extra_material_refs"].as_array();
            let material_kind = segment["material_id"]
                .as_str()
                .and_then(|id| resolved_material_kind(id, &material_kinds));
            let referenced_material_kinds = refs
                .into_iter()
                .flatten()
                .map(|reference| {
                    reference
                        .as_str()
                        .and_then(|id| resolved_material_kind(id, &material_kinds))
                        .unwrap_or_else(|| "unresolved".into())
                })
                .collect();
            let speed_material_matches = refs.is_some_and(|references| {
                references.iter().any(|reference| {
                    let Some(id) = reference.as_str() else {
                        return false;
                    };
                    let Some(material) = materials["speeds"]
                        .as_array()
                        .and_then(|items| items.iter().find(|item| item["id"] == id))
                    else {
                        return false;
                    };
                    speed.is_some() && material["speed"].as_f64() == speed
                })
            });
            parsed_segments.push(Segment {
                id: segment["id"].as_str().map(str::to_owned),
                material_id: segment["material_id"].as_str().map(str::to_owned),
                reference_ids: refs.into_iter().flatten().cloned().collect(),
                keyframe_ids: segment["keyframe_refs"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .cloned()
                    .collect(),
                source,
                target,
                speed,
                source_to_target_ratio,
                render_index: segment["render_index"].as_i64(),
                material_kind,
                referenced_material_kinds,
                speed_material_matches,
                extra_material_ref_count: refs.map_or(0, Vec::len),
                keyframe_ref_count: segment["keyframe_refs"].as_array().map_or(0, Vec::len),
            });
        }
        parsed_tracks.push(Track {
            kind: safe_label(kind),
            segments: parsed_segments,
        });
    }
    Ok(Summary {
        project_id: draft["id"].as_str().map(str::to_owned),
        format_version,
        editor_version: draft["new_version"]
            .as_str()
            .filter(|version| {
                version.len() <= 32
                    && version
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || byte == b'.')
            })
            .map(str::to_owned),
        duration_raw: draft["duration"]
            .as_u64()
            .context("Missing draft duration")?,
        fps: draft["fps"]
            .as_f64()
            .or_else(|| draft["fps"].as_str()?.parse::<f64>().ok())
            .filter(|fps| fps.is_finite() && *fps > 0.0 && *fps <= 2400.0),
        tracks: parsed_tracks,
        material_counts,
        keyframe_counts,
        materials_by_id,
        keyframe_groups,
        config_fields: draft["config"]
            .as_object()
            .map(|fields| {
                fields
                    .iter()
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect()
            })
            .unwrap_or_default(),
    })
}

fn changed_fields(before: &ObservedSegment, after: &ObservedSegment) -> Vec<&'static str> {
    let left = &before.segment;
    let right = &after.segment;
    let mut fields = Vec::new();
    if before.track_kind != after.track_kind {
        fields.push("track");
    }
    if left.source != right.source {
        fields.push("source_timerange");
    }
    if left.target != right.target {
        fields.push("target_timerange");
    }
    if left.speed != right.speed {
        fields.push("speed");
    }
    if left.render_index != right.render_index {
        fields.push("render_index");
    }
    if left.material_id != right.material_id {
        fields.push("material_id");
    }
    if left.material_kind != right.material_kind {
        fields.push("material_kind");
    }
    if left.reference_ids != right.reference_ids {
        fields.push("extra_material_refs");
    }
    if left.referenced_material_kinds != right.referenced_material_kinds {
        fields.push("referenced_material_kinds");
    }
    if left.keyframe_ids != right.keyframe_ids {
        fields.push("keyframe_refs");
    }
    if left.speed_material_matches != right.speed_material_matches {
        fields.push("speed_material");
    }
    fields
}

fn changed_map_keys(
    before: &BTreeMap<String, Value>,
    after: &BTreeMap<String, Value>,
) -> Vec<String> {
    before
        .keys()
        .chain(after.keys())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .filter(|key| before.get(*key) != after.get(*key))
        .map(|key| safe_label(key))
        .collect()
}

fn material_changes(before: &Summary, after: &Summary) -> BTreeMap<String, MaterialChanges> {
    let mut changes = BTreeMap::<String, MaterialChanges>::new();
    for ((kind, id), old) in &before.materials_by_id {
        let counts = changes.entry(safe_label(kind)).or_default();
        match after.materials_by_id.get(&(kind.clone(), id.clone())) {
            Some(new) if new != old => counts.modified += 1,
            None => counts.removed += 1,
            _ => {}
        }
    }
    for (kind, id) in after.materials_by_id.keys() {
        if !before
            .materials_by_id
            .contains_key(&(kind.clone(), id.clone()))
        {
            changes.entry(safe_label(kind)).or_default().added += 1;
        }
    }
    changes.retain(|_, counts| counts.added + counts.removed + counts.modified > 0);
    changes
}

fn segment_index(summary: &Summary) -> Result<BTreeMap<&str, ObservedSegment>> {
    let mut index = BTreeMap::new();
    for track in &summary.tracks {
        for segment in &track.segments {
            let id = segment.id.as_deref().context("Segment has no ID")?;
            ensure!(
                index
                    .insert(
                        id,
                        ObservedSegment {
                            track_kind: track.kind.clone(),
                            segment: segment.clone(),
                        }
                    )
                    .is_none(),
                "Duplicate segment ID"
            );
        }
    }
    Ok(index)
}

fn count_delta(
    before: &BTreeMap<String, usize>,
    after: &BTreeMap<String, usize>,
) -> BTreeMap<String, i64> {
    before
        .keys()
        .chain(after.keys())
        .map(|kind| {
            let old = before.get(kind).copied().unwrap_or_default() as i64;
            let new = after.get(kind).copied().unwrap_or_default() as i64;
            (kind.clone(), new - old)
        })
        .filter(|(_, delta)| *delta != 0)
        .collect()
}

/// Compare snapshots of the same draft by segment ID. IDs are used locally
/// for matching but never emitted. This does not infer a command history.
/// Fails if either file is invalid, project IDs differ, or segment IDs are
/// missing or duplicated. Reported times remain in the draft's raw units.
pub fn compare(before: &Path, after: &Path) -> Result<Comparison> {
    let before = inspect(before)?;
    let after = inspect(after)?;
    ensure!(
        before.project_id.is_some() && before.project_id == after.project_id,
        "Drafts do not have the same project ID"
    );
    let old = segment_index(&before)?;
    let new = segment_index(&after)?;
    let mut added_segments = Vec::new();
    let mut removed_segments = Vec::new();
    let mut changed_segments = Vec::new();
    for (id, previous) in &old {
        if let Some(current) = new.get(id) {
            if previous != current {
                changed_segments.push(SegmentChange {
                    changed_fields: changed_fields(previous, current),
                    before: previous.clone(),
                    after: current.clone(),
                });
            }
        } else {
            removed_segments.push(previous.clone());
        }
    }
    for (id, current) in &new {
        if !old.contains_key(id) {
            added_segments.push(current.clone());
        }
    }
    Ok(Comparison {
        before_duration_raw: before.duration_raw,
        after_duration_raw: after.duration_raw,
        added_segments,
        removed_segments,
        changed_segments,
        material_count_delta: count_delta(&before.material_counts, &after.material_counts),
        keyframe_count_delta: count_delta(&before.keyframe_counts, &after.keyframe_counts),
        material_changes: material_changes(&before, &after),
        changed_keyframe_groups: changed_map_keys(&before.keyframe_groups, &after.keyframe_groups),
        changed_config_fields: changed_map_keys(&before.config_fields, &after.config_fields),
    })
}

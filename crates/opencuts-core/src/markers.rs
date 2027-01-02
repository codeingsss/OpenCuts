//! Named sequence positions. Marker edits do not change source media or export length.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};

/// A named position on the project timeline, measured in integer nanoseconds.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Marker {
    pub at: u64,
    pub label: String,
}

/// Reject duplicate or unsorted times and labels that cannot be displayed safely.
pub(crate) fn validate(markers: &[Marker]) -> Result<()> {
    let mut previous = None;
    for marker in markers {
        ensure!(marker.at < u64::MAX, "Marker time overflow");
        ensure!(
            previous.is_none_or(|time| marker.at > time),
            "Markers must be sorted and have unique times"
        );
        ensure!(
            !marker.label.is_empty()
                && marker.label.trim() == marker.label
                && marker.label.chars().count() <= 80
                && !marker.label.chars().any(char::is_control),
            "Marker label must be 1–80 printable characters without edge spaces"
        );
        previous = Some(marker.at);
    }
    Ok(())
}

pub(crate) fn add(markers: &mut Vec<Marker>, at: u64, label: String) -> Result<()> {
    let index = match markers.binary_search_by_key(&at, |marker| marker.at) {
        Ok(_) => anyhow::bail!("Marker already exists at this time"),
        Err(index) => index,
    };
    markers.insert(index, Marker { at, label });
    Ok(())
}

pub(crate) fn move_to(markers: &mut Vec<Marker>, from: u64, to: u64) -> Result<()> {
    ensure!(from != to, "Marker time is unchanged");
    let index = markers
        .binary_search_by_key(&from, |marker| marker.at)
        .map_err(|_| anyhow::anyhow!("Missing marker"))?;
    ensure!(
        markers
            .binary_search_by_key(&to, |marker| marker.at)
            .is_err(),
        "Marker already exists at this time"
    );
    let mut marker = markers.remove(index);
    marker.at = to;
    let position = markers
        .binary_search_by_key(&to, |other| other.at)
        .unwrap_or_else(|position| position);
    markers.insert(position, marker);
    Ok(())
}

pub(crate) fn rename(markers: &mut [Marker], at: u64, label: String) -> Result<()> {
    let index = markers
        .binary_search_by_key(&at, |marker| marker.at)
        .map_err(|_| anyhow::anyhow!("Missing marker"))?;
    markers[index].label = label;
    Ok(())
}

pub(crate) fn remove(markers: &mut Vec<Marker>, at: u64) -> Result<()> {
    let index = markers
        .binary_search_by_key(&at, |marker| marker.at)
        .map_err(|_| anyhow::anyhow!("Missing marker"))?;
    markers.remove(index);
    Ok(())
}

pub(crate) fn interval(markers: &[Marker], start: u64, end: u64) -> Vec<Marker> {
    markers
        .iter()
        .filter(|marker| start <= marker.at && marker.at < end)
        .map(|marker| Marker {
            at: marker.at - start,
            label: marker.label.clone(),
        })
        .collect()
}

//! Editable plain-text captions and SubRip exchange. Times are integer nanoseconds.
use anyhow::{Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// A half-open caption interval on the project timeline.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Caption {
    pub at: u64,
    pub end: u64,
    pub text: String,
}

pub(crate) fn validate(captions: &[Caption]) -> Result<()> {
    let mut previous = None;
    for caption in captions {
        ensure!(
            caption.at < caption.end && caption.end < u64::MAX,
            "Caption must have a valid positive interval"
        );
        ensure!(
            previous.is_none_or(|at| caption.at > at),
            "Caption starts must be sorted and unique"
        );
        ensure!(
            !caption.text.trim().is_empty()
                && caption.text.chars().count() <= 2000
                && !caption.text.starts_with('\n')
                && !caption.text.ends_with('\n')
                && !caption.text.contains("\n\n")
                && !caption.text.chars().any(|c| c.is_control() && c != '\n'),
            "Caption text must be 1–2000 printable characters without blank lines"
        );
        previous = Some(caption.at);
    }
    Ok(())
}

pub(crate) fn add(captions: &mut Vec<Caption>, caption: Caption) -> Result<()> {
    let index = match captions.binary_search_by_key(&caption.at, |item| item.at) {
        Ok(_) => bail!("Caption already starts at this time"),
        Err(index) => index,
    };
    captions.insert(index, caption);
    Ok(())
}

pub(crate) fn update(captions: &mut Vec<Caption>, from: u64, caption: Caption) -> Result<()> {
    let index = captions
        .binary_search_by_key(&from, |item| item.at)
        .map_err(|_| anyhow::anyhow!("Missing caption"))?;
    captions.remove(index);
    add(captions, caption)
}

pub(crate) fn remove(captions: &mut Vec<Caption>, at: u64) -> Result<()> {
    let index = captions
        .binary_search_by_key(&at, |item| item.at)
        .map_err(|_| anyhow::anyhow!("Missing caption"))?;
    captions.remove(index);
    Ok(())
}

/// Flatten overlapping captions into disjoint display intervals within `[start, end)`.
/// Times are integer nanoseconds relative to `start`. Text is stacked in source order.
/// Rejects stacks whose combined text exceeds the project's 2000-character caption limit.
pub fn composite_captions(captions: &[Caption], start: u64, end: u64) -> Result<Vec<Caption>> {
    ensure!(start < end, "End must be after start");
    validate(captions)?;
    let mut events = Vec::<(u64, bool, usize)>::new();
    for (index, caption) in captions.iter().enumerate() {
        let from = caption.at.max(start);
        let to = caption.end.min(end);
        if from < to {
            events.push((from, true, index));
            events.push((to, false, index));
        }
    }
    // At a shared boundary, remove ending cues before activating new cues.
    events.sort_unstable();
    let mut active = BTreeSet::<usize>::new();
    let mut result = Vec::new();
    let mut cursor = start;
    let mut position = 0;
    while position < events.len() {
        let boundary = events[position].0;
        if cursor < boundary && !active.is_empty() {
            let text = active
                .iter()
                .map(|index| captions[*index].text.as_str())
                .collect::<Vec<_>>()
                .join("\n");
            ensure!(
                text.chars().count() <= 2000,
                "Overlapping caption text exceeds 2000 characters"
            );
            result.push(Caption {
                at: cursor - start,
                end: boundary - start,
                text,
            });
        }
        while position < events.len() && events[position].0 == boundary {
            let (_, begins, index) = events[position];
            if begins {
                active.insert(index);
            } else {
                active.remove(&index);
            }
            position += 1;
        }
        cursor = boundary;
    }
    Ok(result)
}

fn parse_time(value: &str) -> Result<u64> {
    let (hours, rest) = value
        .split_once(':')
        .ok_or_else(|| anyhow::anyhow!("Invalid subtitle time"))?;
    let (minutes, rest) = rest
        .split_once(':')
        .ok_or_else(|| anyhow::anyhow!("Invalid subtitle time"))?;
    let (seconds, milliseconds) = rest
        .split_once(',')
        .ok_or_else(|| anyhow::anyhow!("Invalid subtitle time"))?;
    ensure!(
        hours.len() >= 2 && minutes.len() == 2 && seconds.len() == 2 && milliseconds.len() == 3,
        "Invalid subtitle time"
    );
    let h: u64 = hours.parse()?;
    let m: u64 = minutes.parse()?;
    let s: u64 = seconds.parse()?;
    let ms: u64 = milliseconds.parse()?;
    ensure!(m < 60 && s < 60, "Invalid subtitle time");
    h.checked_mul(3_600_000)
        .and_then(|v| v.checked_add(m * 60_000 + s * 1_000 + ms))
        .and_then(|v| v.checked_mul(1_000_000))
        .ok_or_else(|| anyhow::anyhow!("Subtitle time overflow"))
}

fn format_time(ms: u128) -> String {
    let h = ms / 3_600_000;
    let m = ms / 60_000 % 60;
    let s = ms / 1_000 % 60;
    let milli = ms % 1_000;
    format!("{h:02}:{m:02}:{s:02},{milli:03}")
}

/// Parse UTF-8 SubRip text into sorted caption intervals. Reject malformed blocks.
/// Captions can extend a project's duration; the caller adds them through `Command`.
pub fn parse_srt(input: &str) -> Result<Vec<Caption>> {
    let normalized = input.trim_start_matches('\u{feff}').replace("\r\n", "\n");
    let mut result = Vec::new();
    for block in normalized
        .split("\n\n")
        .filter(|block| !block.trim().is_empty())
    {
        let mut lines = block.lines();
        let index: usize = lines
            .next()
            .ok_or_else(|| anyhow::anyhow!("Missing subtitle index"))?
            .trim()
            .parse()?;
        ensure!(
            index == result.len() + 1,
            "Subtitle indices must be sequential"
        );
        let timing = lines
            .next()
            .ok_or_else(|| anyhow::anyhow!("Missing subtitle timing"))?;
        let (from, to) = timing
            .split_once(" --> ")
            .ok_or_else(|| anyhow::anyhow!("Invalid subtitle timing"))?;
        let at = parse_time(from.trim())?;
        let end = parse_time(to.trim())?;
        let text = lines.collect::<Vec<_>>().join("\n");
        result.push(Caption { at, end, text });
    }
    ensure!(!result.is_empty(), "No subtitles found");
    validate(&result)?;
    Ok(result)
}

/// Write UTF-8 SubRip text, rounding nanoseconds to nearest millisecond.
pub fn to_srt(captions: &[Caption]) -> String {
    let mut result = String::new();
    for (index, caption) in captions.iter().enumerate() {
        let from_ms = (caption.at as u128 + 500_000) / 1_000_000;
        let end_ms = ((caption.end as u128 + 500_000) / 1_000_000).max(from_ms + 1);
        result.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            index + 1,
            format_time(from_ms),
            format_time(end_ms),
            caption.text
        ));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subrip_round_trip_and_invalid_inputs() -> Result<()> {
        let source = "\u{feff}1\r\n00:00:00,250 --> 00:00:01,500\r\n안녕하세요\r\n둘째 줄\r\n\r\n2\r\n00:00:01,500 --> 00:00:02,000\r\nGoodbye\r\n";
        let captions = parse_srt(source)?;
        assert_eq!(captions[0].at, 250_000_000);
        assert_eq!(captions[0].text, "안녕하세요\n둘째 줄");
        assert_eq!(parse_srt(&to_srt(&captions))?, captions);
        assert!(parse_srt("1\n00:00:02,000 --> 00:00:01,000\nBad\n").is_err());
        assert!(parse_srt("1\n00:00:00,000 --> 00:00:01,000\n\n").is_err());
        assert!(parse_srt("1\n00:00:99,000 --> 00:01:00,000\nBad\n").is_err());
        let tiny = Caption {
            at: 1_000_001,
            end: 1_000_002,
            text: "짧음".into(),
        };
        let srt = to_srt(&[tiny]);
        assert_eq!(parse_srt(&srt)?[0].end, 2_000_000);
        Ok(())
    }
}

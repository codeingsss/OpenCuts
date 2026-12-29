//! Ordered single-track sequence. All time values are nanoseconds.
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Half-open video interval with an absolute local source.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Clip {
    pub path: PathBuf,
    pub start: u64,
    pub end: u64,
    pub duration: u64,
    pub codec: String,
    pub audio: Vec<String>,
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
    Trim { index: usize, start: u64, end: u64 },
    Split { index: usize, at: u64 },
}

impl Project {
    /// Reject unsupported versions, invalid intervals and duration overflow.
    pub fn validate(&self) -> Result<()> {
        ensure!(self.version == 1, "Unsupported project version");
        let mut total = 0u64;
        for c in &self.clips {
            ensure!(
                c.path.is_absolute() && c.start < c.end && c.end <= c.duration,
                "Invalid source or range"
            );
            total = total
                .checked_add(c.end - c.start)
                .ok_or_else(|| anyhow::anyhow!("Sequence too long"))?;
        }
        Ok(())
    }
    /// Return a validated snapshot. Failed edits leave the caller's state intact.
    pub fn apply(&self, cmd: Command) -> Result<Self> {
        let mut next = self.clone();
        let clips = &mut next.clips;
        match cmd {
            Command::Append(c) => clips.push(c),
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
    fn split_preserves_range() -> Result<()> {
        let p = Project::default().apply(Command::Append(Clip {
            path: std::env::current_exe()?,
            start: 10,
            end: 20,
            duration: 30,
            codec: "test".into(),
            audio: vec![],
        }))?;
        for at in [0, 10, 20, 21] {
            assert!(p.apply(Command::Split { index: 0, at }).is_err());
        }
        let q = p.apply(Command::Split { index: 0, at: 14 })?;
        assert_eq!((q.clips[0].end, q.clips[1].start), (14, 14));
        assert_eq!(p.clips.len(), 1);
        Ok(())
    }
}

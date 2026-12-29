//! Optional time limits for websites and applications the user picked.
//!
//! Only the user decides what is limited. Nothing is classified, and nothing is recorded
//! except the seconds of the current day for each limit.
//!
//! - Time counts while the target is in the foreground, once per limit and moment, no matter
//!   how many sources report it.
//! - Time that nobody observed, for example while the computer slept, does not count.
//! - Counters start again at local midnight. A different local date is a new day, also after
//!   a change of the clock or the time zone.

use crate::util::Millis;
use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// Longer pauses between two looks were not observed.
const LONGEST_STEP: Duration = Duration::from_secs(3);
/// Counters are written at most this often, and when Eclipse closes.
const SAVE_INTERVAL: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Day {
    date: String,
    /// Milliseconds for each limit.
    used: BTreeMap<String, u64>,
}

pub struct Usage {
    file: PathBuf,
    day: Day,
    last: Option<Instant>,
    saved_at: Option<Instant>,
    dirty: bool,
}

pub fn local_day(now: Millis) -> String {
    let time = DateTime::from_timestamp_millis(now).unwrap_or_default().with_timezone(&Local);
    time.format("%Y-%m-%d").to_string()
}

impl Usage {
    /// Missing or damaged counters start at zero.
    pub fn open(directory: &Path) -> Self {
        let file = directory.join("usage.json");
        let day = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        Self { file, day, last: None, saved_at: None, dirty: false }
    }

    pub fn used(&self, id: &str) -> Duration {
        Duration::from_millis(self.day.used.get(id).copied().unwrap_or(0))
    }

    /// Starts a new day if necessary. Returns whether counters were reset.
    pub fn roll(&mut self, date: &str) -> bool {
        if self.day.date == date {
            return false;
        }
        let reset = !self.day.used.is_empty();
        self.day = Day { date: date.into(), used: BTreeMap::new() };
        self.dirty |= reset;
        reset
    }

    /// Adds the time since the last call to every limit in use.
    pub fn credit(&mut self, in_use: &HashSet<String>, now: Instant) {
        let step = self.last.map_or(Duration::ZERO, |last| now.saturating_duration_since(last));
        self.last = Some(now);
        if step.is_zero() || step > LONGEST_STEP {
            return;
        }
        for id in in_use {
            *self.day.used.entry(id.clone()).or_default() += step.as_millis() as u64;
            self.dirty = true;
        }
    }

    /// Removes counters of limits that no longer exist, and saves if it is time.
    pub fn save_if_due(&mut self, known: &HashSet<String>, now: Instant) {
        if self.day.used.keys().any(|id| !known.contains(id)) {
            let _ = self.forget(known);
        }
        let due = self.saved_at.is_none_or(|time| now.saturating_duration_since(time) >= SAVE_INTERVAL);
        if self.dirty && due {
            self.saved_at = Some(now);
            let _ = self.save(); // Tried again after the next interval.
        }
    }

    /// Deletes the counters of all limits except `known`, on disk too.
    pub fn forget(&mut self, known: &HashSet<String>) -> io::Result<()> {
        let before = self.day.used.len();
        self.day.used.retain(|id, _| known.contains(id));
        if self.day.used.len() == before {
            return Ok(());
        }
        self.dirty = true;
        self.save()
    }

    pub fn save(&mut self) -> io::Result<()> {
        if self.dirty {
            crate::store::write_atomic(&self.file, &serde_json::to_vec(&self.day)?)?;
            self.dirty = false;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn set(ids: &[&str]) -> HashSet<String> {
        ids.iter().map(|id| id.to_string()).collect()
    }

    #[test]
    fn only_observed_time_in_the_foreground_counts() {
        let directory = tempfile::tempdir().unwrap();
        let mut usage = Usage::open(directory.path());
        usage.roll("2026-12-07");
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        for second in 0..=10 {
            usage.credit(&set(&["a"]), at(second));
        }
        assert_eq!(usage.used("a"), Duration::from_secs(10));
        usage.credit(&set(&[]), at(11));
        usage.credit(&set(&["a"]), at(3600)); // The computer slept.
        assert_eq!(usage.used("a"), Duration::from_secs(10));
        usage.credit(&set(&["a", "b"]), at(3601));
        assert_eq!((usage.used("a"), usage.used("b")), (Duration::from_secs(11), Duration::from_secs(1)));
        usage.credit(&set(&["a"]), at(3601)); // A second report of the same moment.
        usage.credit(&set(&["a"]), at(3000));
        assert_eq!(usage.used("a"), Duration::from_secs(11));
    }

    #[test]
    fn counters_survive_a_restart_and_end_with_the_day() {
        let directory = tempfile::tempdir().unwrap();
        let mut usage = Usage::open(directory.path());
        usage.roll("2026-12-07");
        let start = Instant::now();
        usage.credit(&set(&["a", "old"]), start);
        usage.credit(&set(&["a", "old"]), start + Duration::from_secs(2));
        usage.save().unwrap();
        let mut usage = Usage::open(directory.path());
        assert!(!usage.roll("2026-12-07"));
        assert_eq!(usage.used("a"), Duration::from_secs(2));
        usage.forget(&set(&["a"])).unwrap();
        assert!(!std::fs::read_to_string(directory.path().join("usage.json")).unwrap().contains("old"));
        assert!(usage.roll("2026-12-08"));
        assert_eq!(usage.used("a"), Duration::ZERO);
        std::fs::write(directory.path().join("usage.json"), "damaged").unwrap();
        assert_eq!(Usage::open(directory.path()).used("a"), Duration::ZERO);
    }
}

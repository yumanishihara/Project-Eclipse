//! Stored AI classifications.
//!
//! Entries hold a label and two timestamps under a keyed digest. The digest covers
//! the session, the page or application, its content or title, the active tasks, the
//! model, the prompt and the policy version, so a changed context never finds an old
//! entry. Neither content nor addresses are written to disk, and nothing is kept
//! after the session.

use crate::model::Label;
use crate::util::Millis;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

/// Increase when the meaning of labels or the rules around them change.
pub const POLICY_VERSION: &str = "policy-1";
const MAX_ENTRIES: usize = 2000;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    label: Label,
    assessed: Millis,
    expires: Millis,
    /// Never written to disk.
    #[serde(skip)]
    memory_only: bool,
}

pub struct DecisionCache {
    file: PathBuf,
    entries: HashMap<String, Entry>,
    dirty: bool,
}

impl DecisionCache {
    /// A missing or damaged cache is simply empty.
    pub fn open(file: PathBuf) -> Self {
        let entries = std::fs::read(&file).ok().and_then(|data| serde_json::from_slice(&data).ok()).unwrap_or_default();
        Self { file, entries, dirty: false }
    }

    pub fn get(&self, key: &str, now: Millis) -> Option<Label> {
        // An entry from the future means that the clock was changed.
        self.entries.get(key).filter(|entry| entry.assessed <= now && now < entry.expires).map(|entry| entry.label)
    }

    pub fn put(&mut self, key: String, label: Label, now: Millis, lifetime: Millis) {
        self.insert(key, label, now, lifetime, false);
    }

    /// For private websites: the entry ends with the process.
    pub fn put_in_memory(&mut self, key: String, label: Label, now: Millis, lifetime: Millis) {
        self.insert(key, label, now, lifetime, true);
    }

    fn insert(&mut self, key: String, label: Label, now: Millis, lifetime: Millis, memory_only: bool) {
        if lifetime <= 0 {
            return;
        }
        self.entries.retain(|_, entry| entry.expires > now);
        if self.entries.len() >= MAX_ENTRIES {
            if let Some(oldest) =
                self.entries.iter().min_by_key(|(_, entry)| entry.assessed).map(|(key, _)| key.clone())
            {
                self.entries.remove(&oldest);
            }
        }
        self.entries.insert(key, Entry { label, assessed: now, expires: now + lifetime, memory_only });
        self.dirty |= !memory_only;
    }

    pub fn remove(&mut self, key: &str) {
        self.dirty |= self.entries.remove(key).is_some();
    }

    /// The entries are gone only if this succeeds. Otherwise nothing changed.
    pub fn clear(&mut self) -> std::io::Result<()> {
        crate::store::write_atomic(&self.file, b"{}")?;
        self.entries.clear();
        self.dirty = false;
        Ok(())
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// For the end of a session. The entries are gone at once; the file follows, if necessary
    /// with a later [`flush`](Self::flush).
    pub fn forget(&mut self) {
        if !self.entries.is_empty() {
            self.entries.clear();
            self.dirty = true;
            self.flush();
        }
    }

    /// Losing recent entries only costs another assessment, so nobody is told about a
    /// failure. The next call tries again.
    pub fn flush(&mut self) {
        if self.dirty {
            let kept: HashMap<_, _> = self.entries.iter().filter(|(_, entry)| !entry.memory_only).collect();
            let json = serde_json::to_vec(&kept).unwrap_or_default();
            self.dirty = crate::store::write_atomic(&self.file, &json).is_err();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn entries_expire_persist_and_stay_bounded() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("cache.json");
        let mut cache = DecisionCache::open(file.clone());
        cache.put("a".into(), Label::Unproductive, 1000, 500);
        assert_eq!(cache.get("a", 1499), Some(Label::Unproductive));
        assert_eq!(cache.get("a", 1500), None);
        assert_eq!(cache.get("a", 999), None);
        cache.flush();
        assert_eq!(DecisionCache::open(file.clone()).get("a", 1200), Some(Label::Unproductive));
        cache.put_in_memory("private".into(), Label::Neutral, 1000, 500);
        cache.put("b".into(), Label::Neutral, 1000, 500);
        cache.flush();
        let stored = DecisionCache::open(file.clone());
        assert_eq!((cache.len(), stored.len(), stored.get("private", 1200)), (3, 2, None));
        for index in 0..MAX_ENTRIES + 10 {
            cache.put(format!("k{index}"), Label::Neutral, 1000 + index as Millis, 1_000_000);
        }
        assert!(cache.len() <= MAX_ENTRIES);
        std::fs::write(&file, "broken").unwrap();
        assert!(DecisionCache::open(file).is_empty());
    }

    #[test]
    fn failed_writes_are_not_reported_as_success() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("cache.json");
        let mut cache = DecisionCache::open(file.clone());
        cache.put("a".into(), Label::Neutral, 0, 1000);
        cache.flush();
        cache.put("b".into(), Label::Neutral, 0, 1000);
        std::fs::create_dir(directory.path().join("cache.tmp")).unwrap();
        cache.flush();
        assert!(cache.clear().is_err());
        assert_eq!((cache.len(), DecisionCache::open(file.clone()).len()), (2, 1));
        std::fs::remove_dir(directory.path().join("cache.tmp")).unwrap();
        cache.flush();
        assert_eq!(DecisionCache::open(file.clone()).len(), 2, "written by the next attempt");
        cache.clear().unwrap();
        assert!(cache.is_empty() && DecisionCache::open(file).is_empty());
    }

    #[test]
    fn zero_lifetime_disables_the_cache() {
        let directory = tempfile::tempdir().unwrap();
        let mut cache = DecisionCache::open(directory.path().join("cache.json"));
        cache.put("a".into(), Label::Neutral, 0, 0);
        assert!(cache.is_empty());
    }
}

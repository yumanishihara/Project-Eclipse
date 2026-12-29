//! Durable state in one JSON file.
//!
//! The state is small and always written as a whole, so a database would add a
//! dependency without a benefit. Writes go to a temporary file that replaces the
//! old one, and the previous version is kept as a backup.

use crate::model::{Persisted, SCHEMA_VERSION};
use serde_json::Value;
use std::fs::{self, File};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

pub struct Store {
    directory: PathBuf,
}

pub struct Loaded {
    pub state: Persisted,
    /// Something the user should know, for example that damaged settings were reset.
    pub notice: Option<String>,
}

impl Store {
    pub fn open(directory: &Path) -> io::Result<Self> {
        crate::platform::create_private_dir(directory)?;
        Ok(Self { directory: directory.to_path_buf() })
    }

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    fn file(&self) -> PathBuf {
        self.directory.join("state.json")
    }

    fn backup(&self) -> PathBuf {
        self.directory.join("state.backup.json")
    }

    pub fn load(&self) -> Loaded {
        let problem = match read_state(&self.file()) {
            Ok(Some(state)) => return Loaded { state, notice: None },
            Ok(None) if !self.backup().exists() => return Loaded { state: Persisted::default(), notice: None },
            Ok(None) => "The settings file was missing.".to_string(),
            Err(problem) => {
                // Keep the unreadable file: it may be repairable or from a newer version.
                let kept = self.directory.join(format!("state.unreadable-{}.json", crate::util::now_ms()));
                let _ = fs::rename(self.file(), kept);
                problem
            }
        };
        match read_state(&self.backup()) {
            Ok(Some(state)) => {
                Loaded { state, notice: Some(format!("{problem} Eclipse restored the previous version.")) }
            }
            _ => Loaded {
                state: Persisted::default(),
                notice: Some(format!(
                    "{problem} Eclipse started with default settings and kept the old file in its data folder."
                )),
            },
        }
    }

    /// Returns only after the new state is on disk. After an error the old file is unchanged.
    pub fn save(&self, state: &Persisted) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(state).map_err(io::Error::other)?;
        let file = self.file();
        // The backup only helps against damage, so a problem with it does not stop the save. An
        // incomplete copy must not replace a good one.
        if let Ok(previous) = fs::read(&file) {
            let _ = write_atomic(&self.backup(), &previous);
        }
        write_atomic(&file, &json)
    }

    /// Removes the previous state from the backup too, for deletions by the user. Called
    /// after [`save`](Self::save).
    pub fn erase_previous(&self, state: &Persisted) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(state).map_err(io::Error::other)?;
        write_atomic(&self.backup(), &json).or_else(|_| fs::remove_file(self.backup()))
    }
}

pub fn write_atomic(target: &Path, data: &[u8]) -> io::Result<()> {
    let temporary = target.with_extension("tmp");
    let mut file = File::create(&temporary)?;
    file.write_all(data)?;
    file.sync_all()?;
    drop(file);
    fs::rename(&temporary, target)?;
    // On these systems the new name itself is durable only after this.
    #[cfg(unix)]
    if let Some(Ok(folder)) = target.parent().map(File::open) {
        let _ = folder.sync_all();
    }
    Ok(())
}

fn read_state(file: &Path) -> Result<Option<Persisted>, String> {
    let text = match fs::read_to_string(file) {
        Ok(text) => text,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err("The settings file could not be read.".into()),
    };
    let value: Value = serde_json::from_str(&text).map_err(|_| "The settings file was damaged.")?;
    let value = migrate(value)?;
    let mut state: Persisted = serde_json::from_value(value).map_err(|_| "The settings file was damaged.")?;
    sanitize(&mut state);
    Ok(Some(state))
}

/// Brings older files to the current schema, one version at a time.
fn migrate(mut value: Value) -> Result<Value, String> {
    let object = value.as_object_mut().ok_or("The settings file was damaged.")?;
    let mut version = object.get("schemaVersion").and_then(Value::as_u64).unwrap_or(0);
    if version > u64::from(SCHEMA_VERSION) {
        return Err("The settings file was written by a newer version of Eclipse.".into());
    }
    while version < u64::from(SCHEMA_VERSION) {
        // Version 0 has no version number and otherwise the same layout. Add a
        // match on `version` here when the layout changes.
        version += 1;
        object.insert("schemaVersion".into(), version.into());
    }
    Ok(value)
}

/// A file edited by hand must not bring the application into an invalid state.
fn sanitize(state: &mut Persisted) {
    if state.install_key.len() < 32 {
        state.install_key = crate::util::random_hex(32);
    }
    state.settings.clamp();
    for list in [&mut state.settings.strict_list, &mut state.settings.whitelist, &mut state.settings.privacy_list] {
        let mut clean: Vec<String> =
            list.iter().filter_map(|entry| crate::rules::normalize_pattern(entry).ok()).collect();
        clean.sort();
        clean.dedup();
        clean.truncate(crate::model::MAX_LIST_ENTRIES);
        *list = clean;
    }
    state.settings.extra_extension_ids.retain(|id| crate::registration::valid_extension_id(id));
    state.schedules.retain(|schedule| {
        schedule.start_minute < 1440 && schedule.end_minute < 1440 && schedule.days.iter().all(|day| *day < 7)
    });
    state.tasks.truncate(crate::model::MAX_TASKS);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Task;

    fn store() -> (tempfile::TempDir, Store) {
        let directory = tempfile::tempdir().unwrap();
        let store = Store::open(directory.path()).unwrap();
        (directory, store)
    }

    fn with_task(title: &str) -> Persisted {
        let task = Task {
            id: "1".into(),
            title: title.into(),
            active: true,
            done: false,
            check: Default::default(),
            created_at: 0,
            summary: String::new(),
            sessions: 0,
            last_used: None,
            exceptions: Vec::new(),
        };
        Persisted { tasks: vec![task], ..Default::default() }
    }

    #[test]
    fn state_survives_a_restart() {
        let (_directory, store) = store();
        assert!(store.load().notice.is_none());
        let state = with_task("Biology");
        store.save(&state).unwrap();
        assert_eq!(store.load().state, state);
    }

    #[test]
    fn damaged_file_restores_the_backup_and_is_kept() {
        let (directory, store) = store();
        store.save(&with_task("Old")).unwrap();
        store.save(&with_task("New")).unwrap();
        fs::write(directory.path().join("state.json"), "{ not json").unwrap();
        let loaded = store.load();
        assert_eq!(loaded.state.tasks[0].title, "Old");
        assert!(loaded.notice.unwrap().contains("restored"));
        let kept = fs::read_dir(directory.path())
            .unwrap()
            .any(|entry| entry.unwrap().file_name().to_string_lossy().starts_with("state.unreadable"));
        assert!(kept);
    }

    #[test]
    fn failed_writes_are_reported_and_change_nothing() {
        let (directory, store) = store();
        store.save(&with_task("Old")).unwrap();
        // A folder in the place of the temporary file makes writing fail on every system.
        fs::create_dir(directory.path().join("state.tmp")).unwrap();
        assert!(store.save(&with_task("New")).is_err());
        assert_eq!(store.load().state.tasks[0].title, "Old");
        fs::remove_dir(directory.path().join("state.tmp")).unwrap();
        store.save(&with_task("New")).unwrap();
        assert_eq!(store.load().state.tasks[0].title, "New");
    }

    #[test]
    fn deleted_data_also_leaves_the_backup() {
        let (directory, store) = store();
        store.save(&with_task("Secret plan")).unwrap();
        let empty = Persisted::default();
        store.save(&empty).unwrap();
        let backup = directory.path().join("state.backup.json");
        assert!(fs::read_to_string(&backup).unwrap().contains("Secret plan"));
        store.erase_previous(&empty).unwrap();
        assert!(!fs::read_to_string(&backup).unwrap().contains("Secret plan"));
        // If it cannot be replaced, it is removed.
        store.save(&with_task("Secret plan")).unwrap();
        store.save(&empty).unwrap();
        fs::create_dir(directory.path().join("state.backup.tmp")).unwrap();
        store.erase_previous(&empty).unwrap();
        assert!(!backup.exists());
    }

    #[test]
    fn damaged_file_without_backup_starts_with_defaults() {
        let (directory, store) = store();
        for content in ["", "[]", "null", "{\"schemaVersion\":1,\"tasks\":7}"] {
            fs::write(directory.path().join("state.json"), content).unwrap();
            let loaded = store.load();
            assert!(loaded.state.tasks.is_empty());
            assert!(loaded.notice.is_some(), "{content}");
        }
    }

    #[test]
    fn missing_fields_use_defaults_and_old_files_are_migrated() {
        let (directory, store) = store();
        fs::write(
            directory.path().join("state.json"),
            r#"{"settings":{"strictList":["https://www.Example.com/","bad entry"],"excerptChars":999999}}"#,
        )
        .unwrap();
        let loaded = store.load();
        assert!(loaded.notice.is_none());
        assert_eq!(loaded.state.schema_version, SCHEMA_VERSION);
        assert_eq!(loaded.state.settings.strict_list, ["example.com"]);
        assert_eq!(loaded.state.settings.excerpt_chars, 4000);
        assert_eq!(loaded.state.settings.cache_hours, 12);
        assert!(loaded.state.install_key.len() >= 32);
    }

    #[test]
    fn newer_files_are_not_overwritten() {
        let (directory, store) = store();
        fs::write(directory.path().join("state.json"), r#"{"schemaVersion":99}"#).unwrap();
        assert!(store.load().notice.unwrap().contains("newer version"));
        assert!(!directory.path().join("state.json").exists());
    }
}

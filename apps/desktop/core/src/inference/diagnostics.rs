//! A small log that explains how the model was started and why it was not.
//!
//! It contains hardware names, memory sizes and settings. Prompts, page data, tasks and
//! folder names never reach it.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// The older half is dropped when the file becomes larger.
const MAX_BYTES: u64 = 128 * 1024;

#[derive(Default)]
pub struct Diagnostics {
    path: Option<PathBuf>,
    writing: Mutex<()>,
}

impl Diagnostics {
    pub fn new(path: PathBuf) -> Self {
        Self { path: Some(path), writing: Mutex::new(()) }
    }

    /// Problems are ignored: a missing log must not stop the application.
    pub fn write(&self, line: &str) {
        let Some(path) = &self.path else { return };
        let _writing = self.writing.lock().unwrap();
        if std::fs::metadata(path).is_ok_and(|file| file.len() > MAX_BYTES) {
            if let Ok(text) = std::fs::read_to_string(path) {
                let lines: Vec<&str> = text.lines().collect();
                let _ = std::fs::write(path, lines[lines.len() / 2..].join("\n") + "\n");
            }
        }
        if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let time = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
            let _ = writeln!(file, "{time} {}", line.replace(['\n', '\r'], " "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_log_stays_small() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("ai.log");
        let log = Diagnostics::new(path.clone());
        for number in 0..3000 {
            log.write(&format!("entry {number}\n{}", "x".repeat(60)));
        }
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.len() as u64 <= MAX_BYTES + 200);
        assert!(text.lines().last().unwrap().contains("entry 2999 x"));
        Diagnostics::default().write("nowhere");
    }
}

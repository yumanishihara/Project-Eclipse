//! The models Eclipse can download, and the download itself.
//!
//! The list contains only models that were evaluated for this purpose and whose license was
//! checked (evaluations/models.json). A download begins only when the user asks for it. It is
//! the only connection Eclipse makes to the internet: nothing is looked up before, and a
//! finished model is never compared with a newer one.
//!
//! The publisher's commit and the SHA-256 of the file are part of this list for the newer models,
//! and are otherwise taken once from Hugging Face, over HTTPS. They belong to the download until it
//! is finished. An interrupted download continues
//! where it stopped. A file is used only if its digest is right.

use crate::inference::gguf;
use crate::store::write_atomic;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tokio::sync::Notify;
use tokio_util::sync::CancellationToken;

pub struct Model {
    /// The same as in evaluations/models.json.
    pub key: &'static str,
    pub name: &'static str,
    pub parameters: &'static str,
    pub quantization: &'static str,
    pub license: &'static str,
    /// On Hugging Face.
    pub repository: &'static str,
    /// Of the file for llama.cpp, in December 2026. The evaluated files of Qwen3.5 are larger,
    /// because they contain parts for images.
    pub megabytes: u64,
    /// Correct decisions among the 60 of the evaluation.
    pub correct: u32,
    /// They were measured with this file and the prompt of Eclipse, otherwise with Ollama.
    pub tested_in_eclipse: bool,
    /// What the user has to know before choosing it.
    pub caution: Option<&'static str>,
    /// The exact file, if it was checked before. Then nothing is looked up, and a later version of
    /// the publisher is not used.
    pub pin: Option<Pin>,
}

pub struct Pin {
    pub revision: &'static str,
    pub file: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

pub const TEST_DECISIONS: u32 = 60;

/// The recommended one first, then by the number of correct decisions.
pub const MODELS: &[Model] = &[
    Model {
        key: "qwen3.5-4b",
        name: "Qwen3.5-4B",
        parameters: "4B",
        quantization: "Q4_K_M",
        license: "Apache-2.0",
        repository: "unsloth/Qwen3.5-4B-GGUF",
        megabytes: 2741,
        correct: 60,
        tested_in_eclipse: false,
        caution: None,
        pin: None,
    },
    Model {
        key: "qwen3.5-9b",
        name: "Qwen3.5-9B",
        parameters: "9B",
        quantization: "Q4_K_M",
        license: "Apache-2.0",
        repository: "unsloth/Qwen3.5-9B-GGUF",
        megabytes: 5681,
        correct: 60,
        tested_in_eclipse: false,
        caution: None,
        pin: None,
    },
    Model {
        key: "qwen3-4b-instruct",
        name: "Qwen3-4B-Instruct-2507",
        parameters: "4B",
        quantization: "Q4_K_M",
        license: "Apache-2.0",
        repository: "unsloth/Qwen3-4B-Instruct-2507-GGUF",
        megabytes: 2497,
        correct: 58,
        tested_in_eclipse: false,
        caution: None,
        pin: None,
    },
    Model {
        key: "granite-4.1-8b",
        name: "Granite 4.1 8B",
        parameters: "8B",
        quantization: "Q4_K_M",
        license: "Apache-2.0",
        repository: "ibm-granite/granite-4.1-8b-GGUF",
        megabytes: 5348,
        correct: 57,
        tested_in_eclipse: false,
        caution: None,
        pin: None,
    },
    Model {
        key: "granite-4.1-3b",
        name: "Granite 4.1 3B",
        parameters: "3B",
        quantization: "Q4_K_M",
        license: "Apache-2.0",
        repository: "ibm-granite/granite-4.1-3b-GGUF",
        megabytes: 2100,
        correct: 55,
        tested_in_eclipse: false,
        caution: None,
        pin: None,
    },
    Model {
        key: "qwen3.5-2b",
        name: "Qwen3.5-2B",
        parameters: "2B",
        quantization: "Q4_K_M",
        license: "Apache-2.0",
        repository: "unsloth/Qwen3.5-2B-GGUF",
        megabytes: 1281,
        correct: 45,
        tested_in_eclipse: true,
        caution: Some("It blocks much less: in all 166 tests, it let 40 of 77 unrelated pages through."),
        pin: Some(Pin {
            revision: "f6d5376be1edb4d416d56da11e5397a961aca8ae",
            file: "Qwen3.5-2B-Q4_K_M.gguf",
            size: 1_280_835_840,
            sha256: "aaf42c8b7c3cab2bf3d69c355048d4a0ee9973d48f16c731c0520ee914699223",
        }),
    },
    Model {
        key: "qwen3.5-0.8b",
        name: "Qwen3.5-0.8B",
        parameters: "0.8B",
        quantization: "Q4_K_M",
        license: "Apache-2.0",
        repository: "unsloth/Qwen3.5-0.8B-GGUF",
        megabytes: 533,
        correct: 44,
        tested_in_eclipse: true,
        caution: Some(
            "It hardly blocks anything: in all 166 tests, it let 71 of 77 unrelated pages through. Only for computers \
             where no other model runs.",
        ),
        pin: Some(Pin {
            revision: "6ab461498e2023f6e3c1baea90a8f0fe38ab64d0",
            file: "Qwen3.5-0.8B-Q4_K_M.gguf",
            size: 532_517_120,
            sha256: "bd258782e35f7f458f8aced1adc053e6e92e89bc735ba3be89d38a06121dc517",
        }),
    },
];

/// The approved recommendation. Another model is only proposed, never chosen for the user.
pub const RECOMMENDED: &str = "qwen3.5-4b";

/// Models with fewer correct decisions are offered, but never proposed as the best one.
pub const PROPOSED_FROM: u32 = 55;

pub fn by_key(key: &str) -> Option<&'static Model> {
    MODELS.iter().find(|model| model.key == key)
}

const SOURCE: &str = "https://huggingface.co";
/// Left free on the disk besides the model.
const DISK_RESERVE: u64 = 1024 * 1024 * 1024;
const MAX_LISTING: usize = 8 * 1024 * 1024;
const MAX_MODEL: u64 = 64 * 1024 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Phase {
    /// Asks for the size and the digest, and checks what is there already.
    Preparing,
    Downloading,
    /// The connection was lost. The next attempt follows by itself.
    Waiting,
    Verifying,
    Failed,
}

/// A download that runs, or the last one that failed.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub key: &'static str,
    pub phase: Phase,
    pub received: u64,
    /// 0 while it is unknown.
    pub total: u64,
    pub message: Option<String>,
}

/// What is on the disk.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Stored {
    pub finished: Option<PathBuf>,
    /// Bytes of an unfinished download.
    pub partial: u64,
}

/// The exact file. Kept next to it, so that an interrupted download continues with the same
/// one, and a finished one is recognized without the internet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Origin {
    repository: String,
    revision: String,
    file: String,
    size: u64,
    sha256: String,
}

impl Origin {
    fn pinned(model: &Model) -> Option<Self> {
        let pin = model.pin.as_ref()?;
        Some(Self {
            repository: model.repository.into(),
            revision: pin.revision.into(),
            file: pin.file.into(),
            size: pin.size,
            sha256: pin.sha256.into(),
        })
    }

    fn is_valid(&self) -> bool {
        let hex = |text: &str, length| text.len() == length && text.bytes().all(|byte| byte.is_ascii_hexdigit());
        hex(&self.revision, 40)
            && hex(&self.sha256, 64)
            && valid_file(&self.file)
            && (1..=MAX_MODEL).contains(&self.size)
    }
}

/// A plain file name, because it becomes one on this computer.
fn valid_file(name: &str) -> bool {
    name.len() <= 120
        && name.ends_with(".gguf")
        && name.starts_with(|c: char| c.is_ascii_alphanumeric())
        && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
}

#[derive(Debug)]
enum Failure {
    /// Trying again can help.
    Connection(String),
    Final(String),
}

use Failure::{Connection, Final};

fn disk_error(error: io::Error) -> Failure {
    Final(match error.kind() {
        io::ErrorKind::StorageFull => "The disk is full. Free some space and continue.".into(),
        _ => format!("The model could not be saved: {error}"),
    })
}

type Changed = Box<dyn Fn() + Send + Sync>;

pub struct Library {
    folder: PathBuf,
    source: String,
    pauses: Vec<Duration>,
    progress: Mutex<Option<Progress>>,
    wanted: Mutex<Option<(&'static Model, CancellationToken)>>,
    wake: Notify,
    changed: Changed,
}

impl Library {
    pub fn new(folder: PathBuf, changed: Changed) -> Self {
        let pauses = [2, 5, 15, 30, 60].map(Duration::from_secs).to_vec();
        let source = SOURCE.to_string();
        let (progress, wanted, wake) = Default::default();
        Self { folder, source, pauses, progress, wanted, wake, changed }
    }

    /// Another server and short pauses, for tests.
    #[cfg(any(test, feature = "mock-provider"))]
    pub fn with_source(mut self, source: &str) -> Self {
        self.source = source.into();
        self.pauses = vec![Duration::from_millis(20); 3];
        self
    }

    pub fn progress(&self) -> Option<Progress> {
        self.progress.lock().unwrap().clone()
    }

    fn origin_file(&self, model: &Model) -> PathBuf {
        self.folder.join(format!("{}.json", model.key))
    }

    fn partial_file(&self, model: &Model) -> PathBuf {
        self.folder.join(format!("{}.part", model.key))
    }

    fn origin(&self, model: &Model) -> Option<Origin> {
        let origin: Origin = serde_json::from_slice(&fs::read(self.origin_file(model)).ok()?).ok()?;
        let expected = Origin::pinned(model).is_none_or(|pinned| pinned == origin);
        (origin.is_valid() && origin.repository == model.repository && expected).then_some(origin)
    }

    pub fn stored(&self, model: &Model) -> Stored {
        let Some(origin) = self.origin(model) else { return Stored::default() };
        let size = |path: &Path| fs::metadata(path).ok().filter(fs::Metadata::is_file).map(|file| file.len());
        let finished = self.folder.join(&origin.file);
        Stored {
            finished: (size(&finished) == Some(origin.size)).then_some(finished),
            partial: size(&self.partial_file(model)).unwrap_or(0),
        }
    }

    /// Begins or continues. Only one download runs at a time.
    pub fn start(&self, key: &str) -> Result<(), String> {
        let model = by_key(key).ok_or("This model is not on the list.")?;
        let mut wanted = self.wanted.lock().unwrap();
        if wanted.is_some() {
            return Err("Another model is being downloaded.".into());
        }
        *wanted = Some((model, CancellationToken::new()));
        drop(wanted);
        self.report(Progress { key: model.key, phase: Phase::Preparing, received: 0, total: 0, message: None });
        self.wake.notify_one();
        Ok(())
    }

    /// Keeps what was received, so that it can continue later.
    pub fn stop(&self) {
        if let Some((_, token)) = &*self.wanted.lock().unwrap() {
            token.cancel();
        }
    }

    /// Deletes a model that Eclipse downloaded, or what is there of it. Other files are never
    /// touched.
    pub fn remove(&self, key: &str) -> Result<(), String> {
        let model = by_key(key).ok_or("This model is not on the list.")?;
        let wanted = self.wanted.lock().unwrap();
        if wanted.as_ref().is_some_and(|(running, _)| running.key == key) {
            return Err("Stop the download first.".into());
        }
        let mut files = vec![self.partial_file(model)];
        files.extend(self.origin(model).map(|origin| self.folder.join(origin.file)));
        files.push(self.origin_file(model));
        for file in files {
            match fs::remove_file(&file) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    return Err(format!("The model could not be deleted. It may still be in use: {error}"));
                }
                _ => {}
            }
        }
        drop(wanted);
        self.progress.lock().unwrap().take_if(|progress| progress.key == key);
        (self.changed)();
        Ok(())
    }

    /// Deletes what a complete model does not need any more: a second, unfinished copy and a file
    /// that was being written when the computer went off. An unfinished download stays, because it
    /// can continue.
    pub fn tidy(&self) {
        let wanted = self.wanted.lock().unwrap();
        for model in MODELS.iter().filter(|model| wanted.as_ref().is_none_or(|(running, _)| running.key != model.key)) {
            let _ = fs::remove_file(self.origin_file(model).with_extension("tmp"));
            if self.stored(model).finished.is_some() {
                let _ = fs::remove_file(self.partial_file(model));
            }
        }
    }

    fn report(&self, progress: Progress) {
        *self.progress.lock().unwrap() = Some(progress);
        (self.changed)();
    }

    /// Works on downloads. Never returns. `finished` gets every complete model.
    pub async fn run(&self, finished: impl Fn(&'static Model, &Path)) {
        loop {
            self.wake.notified().await;
            let Some((model, token)) = self.wanted.lock().unwrap().clone() else { continue };
            // Dropping the work closes the file and the connection.
            let result = tokio::select! {
                _ = token.cancelled() => None,
                result = self.fetch(model) => Some(result),
            };
            let received = self.stored(model).partial;
            *self.progress.lock().unwrap() = match &result {
                Some(Err(message)) => Some(Progress {
                    key: model.key,
                    phase: Phase::Failed,
                    received,
                    total: self.origin(model).map_or(0, |origin| origin.size),
                    message: Some(message.clone()),
                }),
                _ => None,
            };
            *self.wanted.lock().unwrap() = None;
            if let Some(Ok(path)) = result {
                finished(model, &path);
            }
            (self.changed)();
        }
    }

    async fn fetch(&self, model: &'static Model) -> Result<PathBuf, String> {
        if let Some(path) = self.stored(model).finished {
            return Ok(path);
        }
        let client = self.client().map_err(|error| format!("The download could not be prepared: {error}"))?;
        let mut failures = 0;
        loop {
            let before = self.stored(model).partial;
            let message = match self.attempt(&client, model).await {
                Ok(path) => return Ok(path),
                Err(Final(message)) => return Err(message),
                Err(Connection(message)) => message,
            };
            // As long as something arrives, a bad connection is only slow.
            let received = self.stored(model).partial;
            failures = if received > before { 1 } else { failures + 1 };
            let Some(pause) = self.pauses.get(failures - 1) else { return Err(message) };
            let total = self.origin(model).map_or(0, |origin| origin.size);
            self.report(Progress { key: model.key, phase: Phase::Waiting, received, total, message: Some(message) });
            tokio::time::sleep(*pause).await;
        }
    }

    fn client(&self) -> reqwest::Result<reqwest::Client> {
        // Hugging Face sends files from other servers of its own. The digest decides anyway.
        let secure = self.source.starts_with("https:");
        let redirects = reqwest::redirect::Policy::custom(move |attempt| {
            if attempt.previous().len() > 5 || (secure && attempt.url().scheme() != "https") {
                attempt.stop()
            } else {
                attempt.follow()
            }
        });
        reqwest::Client::builder()
            .user_agent("Eclipse")
            .referer(false)
            .redirect(redirects)
            .connect_timeout(Duration::from_secs(20))
            .read_timeout(Duration::from_secs(45))
            .build()
    }

    async fn attempt(&self, client: &reqwest::Client, model: &'static Model) -> Result<PathBuf, Failure> {
        fs::create_dir_all(&self.folder).map_err(disk_error)?;
        let origin = match self.origin(model) {
            Some(origin) => origin,
            None => {
                let origin = match Origin::pinned(model) {
                    Some(origin) => origin,
                    None => self.look_up(client, model).await?,
                };
                // Nothing that is there can belong to it.
                let _ = fs::remove_file(self.partial_file(model));
                let json = serde_json::to_vec_pretty(&origin).expect("plain data");
                write_atomic(&self.origin_file(model), &json).map_err(disk_error)?;
                origin
            }
        };
        let partial = self.partial_file(model);
        let have = fs::metadata(&partial).map_or(0, |file| file.len());
        if have > origin.size {
            let _ = fs::remove_file(&partial);
            return Err(Connection("The unfinished file was too long and is downloaded again.".into()));
        }
        if have < origin.size {
            let needed = origin.size - have + DISK_RESERVE;
            if let Some(free) = crate::platform::free_disk_space(&self.folder).filter(|free| *free < needed) {
                let gb = |bytes: u64| bytes as f64 / 1e9;
                return Err(Final(format!(
                    "Not enough space on the disk: {:.1} GB are needed, {:.1} GB are free.",
                    gb(needed),
                    gb(free)
                )));
            }
            self.receive(client, model, &origin, &partial, have).await?;
        }
        self.check(model, &origin, &partial).await
    }

    async fn look_up(&self, client: &reqwest::Client, model: &Model) -> Result<Origin, Failure> {
        #[derive(Deserialize)]
        struct Listing {
            sha: String,
            #[serde(default)]
            tags: Vec<String>,
            siblings: Vec<Entry>,
        }
        #[derive(Deserialize)]
        struct Entry {
            rfilename: String,
            lfs: Option<Lfs>,
        }
        #[derive(Deserialize)]
        struct Lfs {
            sha256: String,
            size: u64,
        }
        let url = format!("{}/api/models/{}?blobs=true", self.source, model.repository);
        let mut response = answer(client.get(url).send().await)?;
        let mut body = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(lost)? {
            body.extend(chunk);
            if body.len() > MAX_LISTING {
                return Err(Final("The website of the model sent an unexpected answer.".into()));
            }
        }
        let listing: Listing = serde_json::from_slice(&body)
            .map_err(|_| Final("The website of the model sent an unexpected answer.".into()))?;
        let license = format!("license:{}", model.license.to_lowercase());
        let licenses: Vec<_> = listing.tags.iter().filter(|tag| tag.starts_with("license:")).collect();
        if licenses.iter().any(|tag| **tag != license) {
            return Err(Final("The license of this model has changed, so Eclipse does not download it.".into()));
        }
        let ending = format!("-{}.gguf", model.quantization).to_lowercase();
        let mut found = listing.siblings.into_iter().filter(|entry| {
            let name = entry.rfilename.to_lowercase();
            name.ends_with(&ending) && !name.contains("mmproj")
        });
        let origin = match (found.next(), found.next()) {
            (Some(Entry { rfilename, lfs: Some(lfs) }), None) => Some(Origin {
                repository: model.repository.into(),
                revision: listing.sha,
                file: rfilename,
                size: lfs.size,
                sha256: lfs.sha256.to_lowercase(),
            }),
            _ => None,
        };
        origin
            .filter(Origin::is_valid)
            .ok_or_else(|| Final("The publisher no longer offers this file in the expected form.".into()))
    }

    async fn receive(
        &self,
        client: &reqwest::Client,
        model: &'static Model,
        origin: &Origin,
        partial: &Path,
        have: u64,
    ) -> Result<(), Failure> {
        let url = format!("{}/{}/resolve/{}/{}", self.source, origin.repository, origin.revision, origin.file);
        let mut request = client.get(url);
        if have > 0 {
            request = request.header("Range", format!("bytes={have}-"));
        }
        let mut response = answer(request.send().await)?;
        let continues = response.status() == 206
            && response
                .headers()
                .get("Content-Range")
                .and_then(|range| range.to_str().ok())
                .is_some_and(|range| range.starts_with(&format!("bytes {have}-")));
        if response.status() == 206 && !continues {
            return Err(Connection("The server sent another part of the file.".into()));
        }
        let mut received = if continues { have } else { 0 };
        let mut file = OpenOptions::new()
            .create(true)
            .append(continues)
            .write(true)
            .truncate(!continues)
            .open(partial)
            .map_err(disk_error)?;
        let total = origin.size;
        let mut shown: Option<Instant> = None;
        loop {
            if shown.is_none_or(|time| time.elapsed() >= Duration::from_millis(500)) {
                shown = Some(Instant::now());
                self.report(Progress { key: model.key, phase: Phase::Downloading, received, total, message: None });
            }
            let Some(chunk) = response.chunk().await.map_err(lost)? else { break };
            received += chunk.len() as u64;
            if received > total {
                drop(file);
                let _ = fs::remove_file(partial);
                return Err(Final("The file is larger than announced and was deleted.".into()));
            }
            file.write_all(&chunk).map_err(disk_error)?;
        }
        file.sync_all().map_err(disk_error)?;
        if received < total {
            return Err(Connection("The connection was lost.".into()));
        }
        Ok(())
    }

    async fn check(&self, model: &'static Model, origin: &Origin, partial: &Path) -> Result<PathBuf, Failure> {
        let total = origin.size;
        self.report(Progress { key: model.key, phase: Phase::Verifying, received: total, total, message: None });
        let source = partial.to_path_buf();
        let digest = tokio::task::spawn_blocking(move || digest_of(&source)).await;
        let digest = digest.map_err(|error| Final(error.to_string()))?.map_err(disk_error)?;
        if digest != origin.sha256 {
            let _ = fs::remove_file(partial);
            return Err(Final("The file was damaged on the way and was deleted. Download it again.".into()));
        }
        if let Err(message) = gguf::inspect(partial) {
            let _ = fs::remove_file(partial);
            return Err(Final(message));
        }
        let finished = self.folder.join(&origin.file);
        fs::rename(partial, &finished).map_err(disk_error)?;
        Ok(finished)
    }
}

fn lost(error: reqwest::Error) -> Failure {
    Connection(if error.is_timeout() {
        "The server does not answer.".into()
    } else {
        "The connection was lost.".to_string()
    })
}

fn answer(result: reqwest::Result<reqwest::Response>) -> Result<reqwest::Response, Failure> {
    let response = result.map_err(|error| match error.is_timeout() {
        true => Connection("The server does not answer.".into()),
        false => Connection("Hugging Face cannot be reached. Check your internet connection.".into()),
    })?;
    match response.status().as_u16() {
        200 | 206 => Ok(response),
        408 | 429 | 500..=599 => Err(Connection(format!("The server is busy ({}).", response.status().as_u16()))),
        status => Err(Final(format!("The server refused the download ({status})."))),
    }
}

fn digest_of(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            count => hasher.update(&buffer[..count]),
        }
    }
    Ok(hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_agrees_with_the_evaluation() {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../evaluations/models.json");
        let registry: serde_json::Value = serde_json::from_slice(&fs::read(path).unwrap()).unwrap();
        for model in MODELS.iter().filter(|model| model.pin.is_some()) {
            let files = registry["eclipse_files"].as_array().unwrap();
            let entry = files.iter().find(|entry| entry["key"] == model.key).unwrap();
            let pinned = Origin::pinned(model).unwrap();
            assert!(pinned.is_valid() && model.tested_in_eclipse && model.caution.is_some());
            assert_eq!(model.megabytes, (pinned.size + 500_000) / 1_000_000);
            for (name, value) in [
                ("name", model.name),
                ("parameters", model.parameters),
                ("quantization", model.quantization),
                ("license", model.license),
                ("license_status", "verified"),
                ("gguf_source", &format!("{SOURCE}/{}", model.repository)),
                ("gguf_revision", &pinned.revision),
                ("file", &pinned.file),
                ("sha256", &pinned.sha256),
            ] {
                assert_eq!(entry[name], value, "{}", model.key);
            }
            assert_eq!(entry["file_bytes"], pinned.size);
            assert_eq!(entry["decisions_correct_of_60"], model.correct);
        }
        for model in MODELS.iter().filter(|model| model.pin.is_none()) {
            let entry = registry["models"].as_array().unwrap().iter().find(|entry| entry["key"] == model.key).unwrap();
            assert_eq!(entry["name"], model.name);
            assert_eq!(entry["parameters"], model.parameters);
            assert_eq!(entry["quantization"], model.quantization);
            assert_eq!(entry["license"], model.license);
            assert_eq!(entry["license_status"], "verified");
            assert_eq!(entry["gguf_source"], format!("{SOURCE}/{}", model.repository));
            // The same weights. Only the parts of Qwen3.5 for images can be missing.
            let evaluated = entry["download_bytes"].as_u64().unwrap() / 1_000_000;
            let smallest = if model.key.starts_with("qwen3.5") { evaluated * 8 / 10 } else { evaluated };
            assert!((smallest..=evaluated + 1).contains(&model.megabytes), "{}", model.key);
        }
        assert_eq!(MODELS[0].key, RECOMMENDED);
        assert!(MODELS.windows(2).all(|pair| pair[0].correct >= pair[1].correct));
    }

    #[test]
    fn only_plain_names_become_files() {
        assert!(valid_file("Qwen3.5-4B-Q4_K_M.gguf"));
        for name in ["../a.gguf", "a/b.gguf", "a\\b.gguf", ".gguf", "a.exe", "C:a.gguf", "", "a b.gguf"] {
            assert!(!valid_file(name), "{name}");
        }
    }
}

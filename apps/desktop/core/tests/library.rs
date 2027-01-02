//! Downloads of models from a small server on this computer. The real one is never contacted.

use eclipse_core::library::{by_key, Library, Phase};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

const KEY: &str = "qwen3.5-4b";
const COMMIT: &str = "0123456789012345678901234567890123456789";

#[derive(Default)]
struct Behavior {
    /// Sends only this many bytes of the file for each request.
    cut: Option<usize>,
    /// Never sends the rest.
    hang: bool,
    ignore_range: bool,
    damaged: bool,
    license: Option<&'static str>,
    status: Option<u16>,
}

struct Server {
    address: String,
    requests: Arc<Mutex<Vec<String>>>,
    behavior: Arc<Mutex<Behavior>>,
}

fn model() -> Vec<u8> {
    let mut data = b"GGUF".to_vec();
    data.extend(3u32.to_le_bytes());
    data.extend(0u64.to_le_bytes());
    data.extend(1u64.to_le_bytes());
    for text in ["general.architecture", "simulated"] {
        if text == "simulated" {
            data.extend(8u32.to_le_bytes());
        }
        data.extend((text.len() as u64).to_le_bytes());
        data.extend(text.as_bytes());
    }
    data.extend((0..200_000u32).map(|index| (index % 251) as u8));
    data
}

impl Server {
    async fn start() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let behavior = Arc::new(Mutex::new(Behavior::default()));
        let (log, rules, own) = (requests.clone(), behavior.clone(), address.clone());
        tokio::spawn(async move {
            while let Ok((mut stream, _)) = listener.accept().await {
                let (log, rules, own) = (log.clone(), rules.clone(), own.clone());
                tokio::spawn(async move {
                    let mut request = Vec::new();
                    while !request.ends_with(b"\r\n\r\n") {
                        request.push(stream.read_u8().await?);
                    }
                    let request = String::from_utf8(request).unwrap();
                    log.lock().unwrap().push(request.clone());
                    let (head, body, hang) = respond(&request, &rules.lock().unwrap(), &own);
                    stream.write_all(head.as_bytes()).await?;
                    stream.write_all(&body).await?;
                    stream.flush().await?;
                    if hang {
                        std::future::pending::<()>().await;
                    }
                    std::io::Result::Ok(())
                });
            }
        });
        Self { address, requests, behavior }
    }

    fn library(&self, folder: &Path) -> (Arc<Library>, Arc<Mutex<Vec<PathBuf>>>) {
        let library = Arc::new(Library::new(folder.into(), Box::new(|| {})).with_source(&self.address));
        let finished = Arc::new(Mutex::new(Vec::new()));
        let (running, list) = (library.clone(), finished.clone());
        tokio::spawn(async move { running.run(move |_, path| list.lock().unwrap().push(path.into())).await });
        (library, finished)
    }

    fn set(&self, change: impl FnOnce(&mut Behavior)) {
        change(&mut self.behavior.lock().unwrap());
    }

    fn asked(&self, path: &str) -> usize {
        self.requests.lock().unwrap().iter().filter(|request| request.contains(path)).count()
    }
}

fn respond(request: &str, rules: &Behavior, own: &str) -> (String, Vec<u8>, bool) {
    let path = request.split(' ').nth(1).unwrap();
    let file = model();
    let head = |status: &str, length: usize, more: &str| {
        format!("HTTP/1.1 {status}\r\nContent-Length: {length}\r\nConnection: close\r\n{more}\r\n")
    };
    if let Some(status) = rules.status {
        return (head(&format!("{status} Problem"), 0, ""), Vec::new(), false);
    }
    if path.starts_with("/api/models/unsloth/Qwen3.5-4B-GGUF") {
        let digest: String = Sha256::digest(&file).iter().map(|byte| format!("{byte:02x}")).collect();
        let entry =
            |name: &str| serde_json::json!({ "rfilename": name, "lfs": { "sha256": digest, "size": file.len() } });
        let body = serde_json::json!({
            "sha": COMMIT, "tags": ["gguf", rules.license.unwrap_or("license:apache-2.0")],
            "siblings": [{ "rfilename": "README.md" }, entry("Qwen3.5-4B-Q4_K_S.gguf"), entry("Qwen3.5-4B-Q4_K_M.gguf"), entry("mmproj-Q4_K_M.gguf")]
        });
        let body = body.to_string().into_bytes();
        return (head("200 OK", body.len(), ""), body, false);
    }
    if path.contains("/unsloth/Qwen3.5-0.8B-GGUF/resolve/") {
        return (head("200 OK", file.len(), ""), file, false);
    }
    if path.contains("/resolve/") {
        assert!(path.ends_with(&format!("/{COMMIT}/Qwen3.5-4B-Q4_K_M.gguf")), "{path}");
        return (head("302 Found", 0, &format!("Location: {own}/storage\r\n")), Vec::new(), false);
    }
    let range = request.lines().find_map(|line| line.to_lowercase().strip_prefix("range: bytes=").map(String::from));
    let from = range.and_then(|range| range.trim_end_matches('-').parse().ok()).filter(|_| !rules.ignore_range);
    let mut rest = file[from.unwrap_or(0)..].to_vec();
    if rules.damaged {
        *rest.last_mut().unwrap() ^= 1;
    }
    let head = match from {
        Some(from) => {
            let range = format!("Content-Range: bytes {from}-{}/{}\r\n", file.len() - 1, file.len());
            head("206 Partial Content", rest.len(), &range)
        }
        None => head("200 OK", rest.len(), ""),
    };
    rest.truncate(rules.cut.unwrap_or(usize::MAX));
    (head, rest, rules.hang)
}

async fn until(label: &str, check: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < end, "timed out: {label}");
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
}

fn failed(library: &Library) -> Option<String> {
    library.progress().filter(|progress| progress.phase == Phase::Failed)?.message
}

#[tokio::test(flavor = "multi_thread")]
async fn a_model_is_downloaded_checked_and_found_again() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().await;
    let (library, finished) = server.library(folder.path());
    assert_eq!(library.stored(by_key(KEY).unwrap()).finished, None);
    assert!(server.requests.lock().unwrap().is_empty(), "nothing is asked before the user wants it");

    library.start(KEY).unwrap();
    assert!(library.start("granite-4.1-3b").is_err(), "one at a time");
    until("finished", || !finished.lock().unwrap().is_empty()).await;
    let path = finished.lock().unwrap()[0].clone();
    assert_eq!(path.file_name().unwrap(), "Qwen3.5-4B-Q4_K_M.gguf");
    assert_eq!(std::fs::read(&path).unwrap(), model());
    until("idle", || library.progress().is_none()).await;
    for request in server.requests.lock().unwrap().iter() {
        let request = request.to_lowercase();
        assert!(!request.contains("cookie") && !request.contains("referer") && !request.contains("authorization"));
    }

    // After a restart, and without the server.
    let count = server.requests.lock().unwrap().len();
    let (library, finished) = server.library(folder.path());
    assert_eq!(library.stored(by_key(KEY).unwrap()).finished, Some(path.clone()));
    library.start(KEY).unwrap();
    until("reused", || !finished.lock().unwrap().is_empty()).await;
    assert_eq!(server.requests.lock().unwrap().len(), count);

    let own = folder.path().join("own-model.gguf");
    std::fs::write(&own, "of the user").unwrap();
    until("idle", || library.progress().is_none()).await;
    library.remove(KEY).unwrap();
    assert!(!path.exists() && own.exists());
    assert_eq!(library.stored(by_key(KEY).unwrap()), Default::default());
}

#[tokio::test(flavor = "multi_thread")]
async fn an_interrupted_download_continues_where_it_stopped() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().await;
    server.set(|rules| rules.cut = Some(60_000));
    let (library, finished) = server.library(folder.path());
    library.start(KEY).unwrap();
    // More interruptions than allowed failures, but each one brings a part.
    until("finished", || !finished.lock().unwrap().is_empty()).await;
    assert_eq!(server.asked("/api/models"), 1, "always the same file");
    assert_eq!(server.asked("GET /storage"), 4);
    assert_eq!(server.requests.lock().unwrap().iter().filter(|one| one.to_lowercase().contains("range:")).count(), 6);
}

#[tokio::test(flavor = "multi_thread")]
async fn stopping_keeps_the_part_even_for_the_next_start() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().await;
    server.set(|rules| (rules.cut, rules.hang) = (Some(100_000), true));
    let (library, _) = server.library(folder.path());
    library.start(KEY).unwrap();
    let stored = |library: &Library| library.stored(by_key(KEY).unwrap());
    until("a part is there", || stored(&library).partial == 100_000).await;
    assert!(library.remove(KEY).is_err(), "not while it runs");
    library.stop();
    until("stopped", || library.progress().is_none()).await;
    assert_eq!((stored(&library).partial, stored(&library).finished.clone()), (100_000, None));

    // Cleaning up keeps what can continue.
    let half = folder.path().join("qwen3.5-4b.tmp");
    std::fs::write(&half, "{").unwrap();
    library.tidy();
    assert_eq!(stored(&library).partial, 100_000);
    assert!(!half.exists());

    // This server does not know ranges, so everything is sent again.
    server.set(|rules| *rules = Behavior { ignore_range: true, ..Default::default() });
    let (library, finished) = server.library(folder.path());
    library.start(KEY).unwrap();
    until("finished", || !finished.lock().unwrap().is_empty()).await;
    let path = finished.lock().unwrap()[0].clone();
    assert_eq!(std::fs::read(&path).unwrap(), model());

    // A second copy is useless as soon as the model is complete.
    until("idle", || library.progress().is_none()).await;
    let (second, own) = (folder.path().join("qwen3.5-4b.part"), folder.path().join("own.part"));
    std::fs::write(&second, "again").unwrap();
    std::fs::write(&own, "of the user").unwrap();
    for _ in 0..2 {
        library.tidy();
        assert!(!second.exists() && own.exists() && path.exists());
    }
    assert_eq!(stored(&library).finished, Some(path));
}

#[tokio::test(flavor = "multi_thread")]
async fn wrong_files_are_never_used() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().await;
    server.set(|rules| rules.damaged = true);
    let (library, finished) = server.library(folder.path());
    library.start(KEY).unwrap();
    until("damaged", || failed(&library).is_some_and(|text| text.contains("damaged"))).await;
    assert_eq!(library.stored(by_key(KEY).unwrap()), Default::default(), "it was deleted");

    library.remove(KEY).unwrap();
    server.set(|rules| *rules = Behavior { license: Some("license:other"), ..Default::default() });
    library.start(KEY).unwrap();
    until("license", || failed(&library).is_some_and(|text| text.contains("license"))).await;
    assert_eq!(server.asked("GET /storage"), 1, "nothing was downloaded");
    assert!(finished.lock().unwrap().is_empty());
}

/// The list names the exact file of these models, so the website is not asked which one it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_pinned_model_is_only_accepted_as_it_was_checked() {
    for key in ["qwen3.5-2b", "qwen3.5-0.8b"] {
        assert!(by_key(key).unwrap().pin.is_some(), "{key}");
    }
    let (key, model) = ("qwen3.5-0.8b", by_key("qwen3.5-0.8b").unwrap());
    let pin = model.pin.as_ref().unwrap();
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().await;
    let (library, finished) = server.library(folder.path());
    library.start(key).unwrap();
    until("too short", || failed(&library).is_some()).await;
    assert_eq!(server.asked("/api/models"), 0);
    let exact = format!("/unsloth/Qwen3.5-0.8B-GGUF/resolve/{}/{}", pin.revision, pin.file);
    assert!(server.asked(&exact) > 0);
    assert_eq!(server.asked("/resolve/"), server.asked(&exact));

    // The digest of the list decides about the finished file.
    let notes: serde_json::Value =
        serde_json::from_slice(&std::fs::read(folder.path().join(format!("{key}.json"))).unwrap()).unwrap();
    assert_eq!((&notes["sha256"], &notes["size"]), (&pin.sha256.into(), &pin.size.into()));
    // Notes about another version do not count, even if a file fits to them.
    let other = serde_json::json!({
        "repository": model.repository, "revision": COMMIT, "file": pin.file, "size": 5, "sha256": "0".repeat(64),
    });
    std::fs::write(folder.path().join(format!("{key}.json")), other.to_string()).unwrap();
    std::fs::write(folder.path().join(pin.file), "other").unwrap();
    assert_eq!(library.stored(model), Default::default());
    assert!(finished.lock().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_server_with_problems_is_tried_a_few_times() {
    let folder = tempfile::tempdir().unwrap();
    let server = Server::start().await;
    let (library, finished) = server.library(folder.path());
    server.set(|rules| rules.status = Some(503));
    library.start(KEY).unwrap();
    until("failed", || failed(&library).is_some_and(|text| text.contains("503"))).await;
    assert_eq!(server.requests.lock().unwrap().len(), 4);
    server.set(|rules| rules.status = Some(404));
    library.start(KEY).unwrap();
    until("refused", || failed(&library).is_some_and(|text| text.contains("404"))).await;
    assert_eq!(server.requests.lock().unwrap().len(), 5, "no use in trying again");
    server.set(|rules| rules.status = None);
    library.start(KEY).unwrap();
    until("works again", || !finished.lock().unwrap().is_empty()).await;

    let folder = tempfile::tempdir().unwrap();
    let nobody = Server { address: "http://127.0.0.1:9".into(), ..Server::start().await };
    let (library, _) = nobody.library(folder.path());
    library.start(KEY).unwrap();
    until("offline", || failed(&library).is_some_and(|text| text.contains("internet connection"))).await;
}

/// Contacts Hugging Face, therefore only with `ECLIPSE_TEST_HUGGING_FACE=1`. Receives a few
/// megabytes of each model on the list, stops and continues.
#[tokio::test(flavor = "multi_thread")]
async fn the_real_server_offers_every_model() {
    if std::env::var_os("ECLIPSE_TEST_HUGGING_FACE").is_none() {
        eprintln!("skipped: ECLIPSE_TEST_HUGGING_FACE is not set");
        return;
    }
    const PART: u64 = 3 << 20;
    let folder = tempfile::tempdir().unwrap();
    let library = Arc::new(Library::new(folder.path().into(), Box::new(|| {})));
    let running = library.clone();
    tokio::spawn(async move { running.run(|_, _| {}).await });
    for model in eclipse_core::library::MODELS {
        let mut before = 0;
        for _ in 0..2 {
            library.start(model.key).unwrap();
            let begun = Instant::now();
            loop {
                let progress = library.progress().expect("the download runs");
                assert_ne!(progress.phase, Phase::Failed, "{}: {:?}", model.key, progress.message);
                if progress.total > 0 {
                    let megabytes = progress.total as f64 / 1e6;
                    assert!((megabytes - model.megabytes as f64).abs() <= 1.0, "{}: {megabytes} MB", model.key);
                }
                if library.stored(model).partial >= before + PART {
                    break;
                }
                assert!(begun.elapsed() < Duration::from_secs(60), "{}: too slow", model.key);
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            library.stop();
            while library.progress().is_some() {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
            let now = library.stored(model).partial;
            assert!(now >= before + PART, "{}: nothing is kept", model.key);
            before = now;
        }
        let start = std::fs::read(folder.path().join(format!("{}.part", model.key))).unwrap();
        assert!(start.starts_with(b"GGUF"));
        library.remove(model.key).unwrap();
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 0);
    }
}

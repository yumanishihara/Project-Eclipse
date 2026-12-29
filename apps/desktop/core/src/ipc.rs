//! The connection between the Native Messaging Host and the desktop application,
//! and the desktop side of enforcement.
//!
//! The channel is a named pipe on Windows and a socket elsewhere, reachable for the
//! current user only. Both sides also prove that they know a random key from the
//! private data folder. This prevents another user's process from posing as either
//! side. It cannot protect against software that already runs as the same user.
//!
//! Enforcement: a connected browser first receives the current policy and then every
//! change. Decisions carry the policy revision they were made with, and the
//! extension discards a decision whose revision is no longer current.

use crate::engine::{Engine, EngineError};
use crate::framing::{read_frame, write_frame, FrameError, MAX_FRAME};
use crate::platform::{self, Listener, Stream};
use crate::protocol::{self, Body, Failure, Request};
use crate::registration::origin_allowed;
use crate::util::{constant_time_eq, keyed_digest, random_hex};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::io;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::sync::{mpsc, Semaphore};

const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(5);
/// Requests one browser connection may have in progress.
const MAX_PARALLEL: usize = 32;
const MAX_CONNECTIONS: usize = 32;
const KEY_FILE: &str = "ipc.key";

/// First message of the host.
#[derive(Serialize, Deserialize)]
struct Hello {
    v: u64,
    nonce: String,
    /// The extension that started the host, as reported by the browser.
    origin: String,
    /// The browser that started the host, if it was recognized.
    #[serde(default)]
    browser: Option<String>,
}

/// Answer of the desktop application, which proves its identity first.
#[derive(Serialize, Deserialize)]
struct Challenge {
    proof: String,
    nonce: String,
}

#[derive(Serialize, Deserialize)]
struct Proof {
    proof: String,
}

fn denied(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, message)
}

async fn send(stream: &mut (impl AsyncWrite + Unpin), value: &impl Serialize) -> io::Result<()> {
    write_frame(stream, &serde_json::to_vec(value)?).await
}

async fn receive<T: for<'a> Deserialize<'a>>(stream: &mut (impl AsyncRead + Unpin)) -> io::Result<T> {
    match read_frame(stream).await {
        Ok(Some(data)) => Ok(serde_json::from_slice(&data)?),
        Ok(None) => Err(io::ErrorKind::UnexpectedEof.into()),
        Err(FrameError::Broken(error)) => Err(error),
        Err(FrameError::TooLarge) => Err(io::ErrorKind::InvalidData.into()),
    }
}

/// Connects the host to the desktop application.
pub async fn connect(data_dir: &Path, origin: &str, browser: Option<&str>) -> io::Result<Box<dyn Stream>> {
    let key = std::fs::read_to_string(data_dir.join(KEY_FILE))?;
    let handshake = async {
        let mut stream = platform::connect(&platform::endpoint(data_dir)).await?;
        let nonce = random_hex(16);
        let hello = Hello {
            v: protocol::PROTOCOL_VERSION,
            nonce: nonce.clone(),
            origin: origin.into(),
            browser: browser.map(String::from),
        };
        send(&mut stream, &hello).await?;
        let challenge: Challenge = receive(&mut stream).await?;
        if !constant_time_eq(&challenge.proof, &keyed_digest(&key, &["desktop", &nonce])) {
            return Err(denied("The desktop application could not be verified."));
        }
        let proof = keyed_digest(&key, &["host", &challenge.nonce, origin]);
        send(&mut stream, &Proof { proof }).await?;
        Ok(Box::new(stream) as Box<dyn Stream>)
    };
    tokio::time::timeout(HANDSHAKE_TIMEOUT, handshake).await?
}

async fn accept(
    stream: &mut (impl AsyncRead + AsyncWrite + Unpin),
    key: &str,
    extra: &[String],
) -> io::Result<Option<String>> {
    let hello: Hello = receive(stream).await?;
    if hello.v != protocol::PROTOCOL_VERSION || !origin_allowed(&hello.origin, extra) {
        return Err(denied("This extension is not allowed."));
    }
    let nonce = random_hex(16);
    let proof = keyed_digest(key, &["desktop", &hello.nonce]);
    send(stream, &Challenge { proof, nonce: nonce.clone() }).await?;
    let answer: Proof = receive(stream).await?;
    if !constant_time_eq(&answer.proof, &keyed_digest(key, &["host", &nonce, &hello.origin])) {
        return Err(denied("The messaging host could not be verified."));
    }
    Ok(hello.browser)
}

pub struct Server {
    engine: Arc<Engine>,
    listener: Listener,
    key: String,
    /// Released by the operating system when the process ends, even after a crash.
    _lock: std::fs::File,
    /// Called when the user opens Eclipse from the browser.
    open_window: Arc<dyn Fn() + Send + Sync>,
}

impl Server {
    /// Fails if another instance already serves the same data folder. Must be called
    /// inside a Tokio runtime.
    pub fn bind(engine: Arc<Engine>, open_window: Arc<dyn Fn() + Send + Sync>) -> io::Result<Self> {
        let lock = std::fs::File::create(engine.data_dir().join("instance.lock"))?;
        lock.try_lock().map_err(|_| io::Error::from(io::ErrorKind::AddrInUse))?;
        let listener = Listener::bind(&platform::endpoint(engine.data_dir()))?;
        // A new key for every run. Hosts read it again when they reconnect.
        let key = random_hex(32);
        crate::store::write_atomic(&engine.data_dir().join(KEY_FILE), key.as_bytes())?;
        Ok(Self { engine, listener, key, _lock: lock, open_window })
    }

    pub async fn run(mut self) {
        let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let mut number = 0u64;
        loop {
            let Ok(slot) = slots.clone().acquire_owned().await else { return };
            let Ok(stream) = self.listener.accept().await else {
                tokio::time::sleep(Duration::from_millis(200)).await;
                continue;
            };
            number += 1;
            let connection = Connection {
                engine: self.engine.clone(),
                open_window: self.open_window.clone(),
                prefix: format!("{number}:"),
            };
            let key = self.key.clone();
            tokio::spawn(async move {
                let _slot = slot;
                let mut stream = stream;
                let extra = connection.engine.extra_extension_ids();
                let accepted = tokio::time::timeout(HANDSHAKE_TIMEOUT, accept(&mut stream, &key, &extra)).await;
                if let Ok(Ok(browser)) = accepted {
                    connection.engine.browser_connected(&connection.prefix, browser.as_deref());
                    connection.serve(stream).await;
                    connection.engine.browser_disconnected(&connection.prefix);
                }
            });
        }
    }
}

struct Connection {
    engine: Arc<Engine>,
    open_window: Arc<dyn Fn() + Send + Sync>,
    /// Separates the tabs of different browsers and profiles.
    prefix: String,
}

impl Connection {
    async fn serve(&self, stream: impl Stream + 'static) {
        let (mut reader, mut writer) = tokio::io::split(stream);
        let (outgoing, mut queue) = mpsc::channel::<Value>(64);
        let mut policy = self.engine.policy();
        policy.mark_changed();
        let slots = Arc::new(Semaphore::new(MAX_PARALLEL));
        let running = Arc::new(Mutex::new(HashSet::<String>::new()));

        // The pump also ends when the browser stops reading and the write fails.
        let pump = async {
            loop {
                let message = tokio::select! {
                    // A policy change must reach the browser before answers based on it.
                    biased;
                    changed = policy.changed() => match changed {
                        Ok(()) => protocol::event("policy", &*policy.borrow_and_update()),
                        Err(_) => return,
                    },
                    Some(message) = queue.recv() => message,
                };
                let Ok(mut data) = serde_json::to_vec(&message) else { continue };
                if data.len() > MAX_FRAME {
                    // Cannot happen with the limits of the settings. The browser keeps its last
                    // valid policy, and the connection stays usable.
                    let id = message["replyTo"].as_str().map(String::from);
                    let failure = Failure { id, code: "too_large", message: "The answer is too long.".into() };
                    data = serde_json::to_vec(&failure.into_value()).unwrap_or_default();
                }
                if write_frame(&mut writer, &data).await.is_err() {
                    return;
                }
            }
        };
        let receive = async {
            loop {
                let request = match read_frame(&mut reader).await {
                    Ok(Some(data)) => protocol::parse_request(&data),
                    Err(FrameError::TooLarge) => {
                        Err(Failure { id: None, code: "too_large", message: "The message is too long.".into() })
                    }
                    Ok(None) | Err(FrameError::Broken(_)) => return,
                };
                let request = match request {
                    Ok(request) => request,
                    Err(failure) => {
                        let _ = outgoing.send(failure.into_value()).await;
                        continue;
                    }
                };
                // Two answers with one identifier could not be told apart.
                if !running.lock().unwrap().insert(request.id.clone()) {
                    let message = "A request with this identifier is still in progress.".into();
                    let _ = outgoing.send(Failure { id: None, code: "duplicate", message }.into_value()).await;
                    continue;
                }
                let running = running.clone();
                let Ok(slot) = slots.clone().acquire_owned().await else { return };
                let (engine, outgoing) = (self.engine.clone(), outgoing.clone());
                let (open_window, prefix) = (self.open_window.clone(), self.prefix.clone());
                tokio::spawn(async move {
                    let _slot = slot;
                    let id = request.id.clone();
                    let response = answer(&engine, &*open_window, &prefix, request).await;
                    running.lock().unwrap().remove(&id);
                    let _ = outgoing.send(response).await;
                });
            }
        };
        tokio::select! {
            _ = pump => {}
            _ = receive => {}
        }
        self.engine.manager().cancel_prefix(&self.prefix);
    }
}

async fn answer(engine: &Engine, open_window: &(dyn Fn() + Send + Sync), prefix: &str, request: Request) -> Value {
    engine.browser_heard(prefix);
    let id = request.id;
    let respond = |result: Result<Value, EngineError>| match result {
        Ok(payload) => protocol::success(&id, payload),
        Err(EngineError::Superseded) => Failure::new(&id, "superseded", "The page or your tasks changed.").into_value(),
        Err(EngineError::Invalid(message)) => Failure::new(&id, "rejected", message).into_value(),
    };
    fn json(value: impl Serialize) -> Value {
        serde_json::to_value(value).unwrap_or_default()
    }
    respond(match request.body {
        Body::GetPolicy {} => Ok(json(&*engine.policy().borrow())),
        Body::Preflight { page, incognito: false } => engine.preflight(&page).map(json),
        Body::Preflight { page, incognito: true } => engine.preflight_incognito(&page).map(json),
        Body::Assess { context, page, content, incognito } => {
            let context = format!("{prefix}{context}");
            match incognito {
                false => engine.assess(&context, &page, &content).await.map(json),
                true => engine.assess_incognito(&context, &page, &content).await.map(json),
            }
        }
        Body::Dispute { context, assessment_id, explanation } => {
            engine.dispute(&format!("{prefix}{context}"), &assessment_id, &explanation).await.map(json)
        }
        Body::Cancel { context } => {
            engine.cancel(&format!("{prefix}{context}"));
            Ok(Value::Null)
        }
        Body::TakeOverBlocking {} => engine.take_over_blocking().map(|_| Value::Null),
        Body::Browser { incognito_access } => {
            engine.set_incognito_access(prefix, incognito_access);
            Ok(Value::Null)
        }
        Body::Activity { limits } => {
            engine.report_activity(prefix, limits);
            Ok(Value::Null)
        }
        Body::OpenApp {} => {
            open_window();
            Ok(Value::Null)
        }
    })
}

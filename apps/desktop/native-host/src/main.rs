//! The bridge between a browser and the desktop application.
//!
//! Chrome starts one host per extension connection. The host forwards messages and
//! makes no decisions: it has no rules, no AI and no storage, and it never logs
//! message content. While the desktop application is not running it answers requests
//! with an error and keeps trying to connect.
//!
//! `--register` and `--unregister` are used by the installer.

// Without this, Windows would show a console window for every browser connection.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

use eclipse_core::framing::{read_frame, write_frame, FrameError};
use eclipse_core::protocol::{self, Body, Failure, Request};
use eclipse_core::{browsers, ipc, platform, registration};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite, WriteHalf};
use tokio::sync::mpsc;

const RETRY_SECONDS: [u64; 5] = [1, 2, 4, 8, 15];

fn main() -> ExitCode {
    let Some(data_dir) = platform::data_dir() else {
        eprintln!("The data folder could not be determined.");
        return ExitCode::FAILURE;
    };
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(origin) = registration::caller(&arguments) {
        let browser = browsers::of_this_process().map(|browser| browser.id);
        return match tokio::runtime::Builder::new_current_thread().enable_all().build() {
            Ok(runtime) => {
                runtime.block_on(bridge(tokio::io::stdin(), tokio::io::stdout(), data_dir, origin, browser));
                // A blocked read of standard input must not delay the exit.
                runtime.shutdown_background();
                ExitCode::SUCCESS
            }
            Err(_) => ExitCode::FAILURE,
        };
    }
    let result = match arguments.first().map(String::as_str).unwrap_or_default() {
        "--register" => std::env::current_exe().and_then(|host| registration::register(&host, &data_dir, &[])),
        "--unregister" => registration::unregister(&data_dir),
        _ => {
            eprintln!(
                "Project Eclipse messaging host. A browser starts this program. Options: --register, --unregister"
            );
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

enum Input {
    Message(Vec<u8>),
    Invalid(Failure),
}

fn host_event(connected: bool) -> Value {
    protocol::event("host", json!({ "desktop": connected }))
}

/// Runs until Chrome closes the connection.
async fn bridge(
    mut stdin: impl AsyncRead + Unpin + Send + 'static,
    mut stdout: impl AsyncWrite + Unpin + Send + 'static,
    data_dir: PathBuf,
    origin: String,
    browser: Option<&'static str>,
) {
    let (to_chrome, mut chrome_queue) = mpsc::channel::<Vec<u8>>(64);
    let (from_chrome, mut input) = mpsc::channel::<Input>(64);
    let writer = tokio::spawn(async move {
        while let Some(data) = chrome_queue.recv().await {
            if write_frame(&mut stdout, &data).await.is_err() {
                return;
            }
        }
    });
    tokio::spawn(async move {
        loop {
            let message = match read_frame(&mut stdin).await {
                Ok(Some(data)) => match protocol::envelope(&data) {
                    Ok(_) => Input::Message(data),
                    Err(failure) => Input::Invalid(failure),
                },
                Err(FrameError::TooLarge) => {
                    Input::Invalid(Failure { id: None, code: "too_large", message: "The message is too long.".into() })
                }
                Ok(None) | Err(FrameError::Broken(_)) => return,
            };
            if from_chrome.send(message).await.is_err() {
                return;
            }
        }
    });

    let send = |value: Value| {
        let to_chrome = to_chrome.clone();
        async move { to_chrome.send(value.to_string().into_bytes()).await.is_ok() }
    };
    let mut attempt = 0;
    let mut announced = false;
    loop {
        let wait = match ipc::connect(&data_dir, &origin, browser).await {
            Ok(stream) => {
                attempt = 0;
                announced = true;
                if !send(host_event(true)).await {
                    break;
                }
                let (mut reader, mut desktop) = tokio::io::split(stream);
                let answers = to_chrome.clone();
                // Not cancelled in the middle of a frame, unlike a branch of the select below.
                let mut forward = tokio::spawn(async move {
                    while let Ok(Some(data)) = read_frame(&mut reader).await {
                        if answers.send(data).await.is_err() {
                            return;
                        }
                    }
                });
                let open = serve(&mut input, &mut desktop, &mut forward, &to_chrome).await;
                forward.abort();
                if !open || !send(host_event(false)).await {
                    break;
                }
                Duration::from_millis(500)
            }
            Err(_) => {
                if !announced {
                    announced = true;
                    if !send(host_event(false)).await {
                        break;
                    }
                }
                let seconds = RETRY_SECONDS[attempt.min(RETRY_SECONDS.len() - 1)];
                attempt += 1;
                Duration::from_secs(seconds)
            }
        };
        let deadline = tokio::time::Instant::now() + wait;
        let mut open = true;
        loop {
            tokio::select! {
                _ = tokio::time::sleep_until(deadline) => break,
                message = input.recv() => match message {
                    None => { open = false; break; }
                    Some(message) => {
                        let (response, launched) = answer_offline(message);
                        if !send(response).await { open = false; break; }
                        // Connect soon after the user started the application.
                        if launched { attempt = 0; break; }
                    }
                }
            }
        }
        if !open {
            break;
        }
    }
    drop(to_chrome);
    let _ = tokio::time::timeout(Duration::from_secs(1), writer).await;
}

/// Forwards requests while connected. Returns false when Chrome closed the connection.
async fn serve(
    input: &mut mpsc::Receiver<Input>,
    desktop: &mut WriteHalf<Box<dyn platform::Stream>>,
    forward: &mut tokio::task::JoinHandle<()>,
    to_chrome: &mpsc::Sender<Vec<u8>>,
) -> bool {
    loop {
        tokio::select! {
            _ = &mut *forward => return true,
            message = input.recv() => match message {
                None => return false,
                Some(Input::Message(data)) => {
                    if write_frame(desktop, &data).await.is_err() {
                        let (response, _) = offline_response(&data);
                        return to_chrome.send(response.to_string().into_bytes()).await.is_ok();
                    }
                }
                Some(Input::Invalid(failure)) => {
                    if to_chrome.send(failure.into_value().to_string().into_bytes()).await.is_err() {
                        return false;
                    }
                }
            }
        }
    }
}

fn answer_offline(input: Input) -> (Value, bool) {
    match input {
        Input::Invalid(failure) => (failure.into_value(), false),
        Input::Message(data) => {
            let (response, open) = offline_response(&data);
            if open {
                if let Err(message) = start_desktop() {
                    let id = response["replyTo"].as_str().unwrap_or_default();
                    return (Failure::new(id, "not_installed", message).into_value(), false);
                }
            }
            (response, open)
        }
    }
}

/// The answer without a desktop application, and whether the user asked to open it. Requests
/// are checked in the same way as by the application.
fn offline_response(data: &[u8]) -> (Value, bool) {
    match protocol::parse_request(data) {
        Ok(Request { id, body: Body::OpenApp {} }) => (protocol::success(&id, Value::Null), true),
        Ok(Request { id, .. }) => {
            (Failure::new(&id, "desktop_unavailable", "The Eclipse application is not running.").into_value(), false)
        }
        Err(failure) => (failure.into_value(), false),
    }
}

/// Starts the application installed next to this program. The path is fixed, and
/// nothing from the browser influences it.
fn start_desktop() -> Result<(), &'static str> {
    let name = if cfg!(windows) { "eclipse-desktop.exe" } else { "eclipse-desktop" };
    let program = std::env::current_exe()
        .ok()
        .and_then(|host| host.parent().map(|folder: &Path| folder.join(name)))
        .filter(|program| program.is_file())
        .ok_or("The Eclipse application was not found.")?;
    platform::spawn_detached(&program).map_err(|_| "The Eclipse application could not be started.")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn start(data_dir: &Path) -> (tokio::io::DuplexStream, tokio::io::DuplexStream, tokio::task::JoinHandle<()>) {
        let (to_host, stdin) = tokio::io::duplex(1 << 20);
        let (stdout, from_host) = tokio::io::duplex(1 << 20);
        let origin = registration::origin(registration::EXTENSION_ID);
        let task = tokio::spawn(bridge(stdin, stdout, data_dir.to_path_buf(), origin, None));
        (to_host, from_host, task)
    }

    async fn read(stream: &mut tokio::io::DuplexStream) -> Value {
        let data = tokio::time::timeout(Duration::from_secs(5), read_frame(stream)).await.unwrap().unwrap().unwrap();
        serde_json::from_slice(&data).unwrap()
    }

    #[tokio::test]
    async fn answers_without_a_desktop_application_and_ends_with_chrome() {
        let directory = tempfile::tempdir().unwrap();
        let (mut to_host, mut from_host, task) = start(directory.path());
        assert_eq!(read(&mut from_host).await["payload"]["desktop"], false);
        write_frame(&mut to_host, br#"{"v":1,"id":"5","type":"get_policy"}"#).await.unwrap();
        let answer = read(&mut from_host).await;
        assert_eq!(
            (answer["replyTo"].as_str(), answer["error"]["code"].as_str()),
            (Some("5"), Some("desktop_unavailable"))
        );
        write_frame(&mut to_host, b"garbage").await.unwrap();
        assert_eq!(read(&mut from_host).await["error"]["code"], "malformed");
        write_frame(&mut to_host, br#"{"v":7,"id":"6","type":"get_policy"}"#).await.unwrap();
        assert_eq!(read(&mut from_host).await["error"]["code"], "unsupported_version");
        write_frame(&mut to_host, br#"{"v":1,"id":"8","type":"open_app","payload":{"program":"x"}}"#).await.unwrap();
        assert_eq!(read(&mut from_host).await["error"]["code"], "invalid_request");
        write_frame(&mut to_host, br#"{"v":1,"id":"7","type":"open_app"}"#).await.unwrap();
        assert_eq!(read(&mut from_host).await["error"]["code"], "not_installed");
        drop(to_host);
        tokio::time::timeout(Duration::from_secs(3), task).await.unwrap().unwrap();
    }
}

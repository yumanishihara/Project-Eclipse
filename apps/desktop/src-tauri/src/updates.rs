//! Updates of Eclipse itself: asked for, downloaded, verified and then installed by the user.
//!
//! The address and the public key are fixed when Eclipse is built. A build without them cannot
//! update itself and says so. The plugin refuses every file without a valid signature, and
//! nothing but the version and the kind of computer is part of the request.

use crate::release;
use eclipse_core::Engine;
use serde::Serialize;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt as _};

const ADDRESS: Option<&str> = option_env!("ECLIPSE_UPDATE_URL");
const KEY: Option<&str> = option_env!("ECLIPSE_UPDATE_KEY");
const DAY: Duration = Duration::from_secs(24 * 60 * 60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
enum Phase {
    #[default]
    Idle,
    Checking,
    Current,
    Available,
    Downloading,
    Ready,
    Failed,
}

#[derive(Clone, Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Status {
    configured: bool,
    phase: Phase,
    version: Option<String>,
    notes: Option<String>,
    received: u64,
    total: u64,
    message: Option<String>,
}

#[derive(Default)]
struct Inner {
    status: Status,
    found: Option<Update>,
    file: Option<Vec<u8>>,
}

#[derive(Default)]
pub struct Updates(Mutex<Inner>);

fn change(app: &AppHandle, action: impl FnOnce(&mut Inner)) {
    action(&mut app.state::<Updates>().0.lock().unwrap_or_else(|error| error.into_inner()));
    let _ = app.emit("updates-changed", ());
}

fn failed(app: &AppHandle, text: &str, problem: impl std::fmt::Display) {
    change(app, |inner| {
        inner.status.phase = Phase::Failed;
        inner.status.message = Some(format!("{text} ({problem})"));
    });
}

/// Changes to a phase with work in the background, unless there already is some.
fn begin(app: &AppHandle, phase: Phase) -> bool {
    let mut begun = false;
    change(app, |inner| {
        begun = !matches!(inner.status.phase, Phase::Checking | Phase::Downloading);
        if begun {
            inner.status.phase = phase;
            inner.status.message = None;
        }
    });
    begun
}

async fn look(app: &AppHandle) -> Result<Option<Update>, String> {
    let (Some(address), Some(key)) = (ADDRESS, KEY) else { return Err("not set up in this build".into()) };
    let address = address.parse().map_err(|_| "invalid address")?;
    let handle = app.clone();
    let updater = app
        .updater_builder()
        .pubkey(key)
        .endpoints(vec![address])
        .and_then(|builder| {
            builder
                .timeout(Duration::from_secs(600))
                // Windows starts the installer and ends Eclipse at once. Restrictions have to end before.
                .on_before_exit(move || {
                    let handle = handle.clone();
                    let end = move || tauri::async_runtime::block_on(release(&handle));
                    let _ = std::thread::spawn(end).join();
                })
                .build()
        })
        .map_err(|error| error.to_string())?;
    updater.check().await.map_err(|error| error.to_string())
}

async fn check(app: &AppHandle) -> bool {
    if !begin(app, Phase::Checking) {
        return false;
    }
    match look(app).await {
        Ok(found) => {
            let available = found.is_some();
            change(app, |inner| {
                inner.status.phase = if available { Phase::Available } else { Phase::Current };
                inner.status.version = found.as_ref().map(|update| update.version.clone());
                inner.status.notes = found.as_ref().and_then(|update| update.body.clone());
                inner.found = found;
                inner.file = None;
            });
            available
        }
        Err(error) => {
            failed(app, "Eclipse could not look for updates.", error);
            false
        }
    }
}

#[tauri::command]
pub fn updates(state: State<Updates>) -> Status {
    let status = state.0.lock().unwrap_or_else(|error| error.into_inner()).status.clone();
    Status { configured: ADDRESS.is_some() && KEY.is_some(), ..status }
}

#[tauri::command]
pub async fn check_updates(app: AppHandle) {
    check(&app).await;
}

#[tauri::command]
pub async fn download_update(app: AppHandle, state: State<'_, Updates>) -> Result<(), String> {
    let found = state.0.lock().unwrap_or_else(|error| error.into_inner()).found.clone();
    let update = found.ok_or("Look for updates first.")?;
    if !begin(&app, Phase::Downloading) {
        return Ok(());
    }
    tauri::async_runtime::spawn(async move {
        let (mut received, mut shown) = (0, 0);
        let progress = |bytes: usize, total: Option<u64>| {
            received += bytes as u64;
            let total = total.unwrap_or(0);
            // A few hundred steps are enough for the eye.
            if received - shown > (total / 200).max(256 * 1024) || received == total {
                shown = received;
                change(&app, |inner| (inner.status.received, inner.status.total) = (received, total));
            }
        };
        // Also verifies the signature.
        match update.download(progress, || {}).await {
            Ok(file) => change(&app, |inner| {
                inner.status.phase = Phase::Ready;
                inner.file = Some(file);
            }),
            Err(error) => failed(&app, "The update was not downloaded completely or is not genuine.", error),
        }
    });
    Ok(())
}

#[tauri::command]
pub async fn install_update(
    app: AppHandle,
    engine: State<'_, Arc<Engine>>,
    state: State<'_, Updates>,
) -> Result<(), String> {
    let snapshot = engine.snapshot();
    if snapshot.session.is_some() || snapshot.gate.is_some_and(|gate| !gate.open) {
        return Err("Eclipse can be updated after the focus session.".into());
    }
    let ready = {
        let inner = state.0.lock().unwrap_or_else(|error| error.into_inner());
        inner.found.clone().zip(inner.file.clone())
    };
    let (update, file) = ready.ok_or("Download the update first.")?;
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(file)).await;
    match installed.map_err(|error| error.to_string()).and_then(|done| done.map_err(|error| error.to_string())) {
        Ok(()) => {
            release(&app).await;
            app.restart();
        }
        Err(error) => {
            failed(&app, "The update could not be installed. Eclipse is unchanged.", error);
            Ok(())
        }
    }
}

/// Looks once a day if the user wants that. Nothing is downloaded without a click.
pub fn look_daily(app: &AppHandle, engine: &Arc<Engine>) {
    if ADDRESS.is_none() || KEY.is_none() {
        return;
    }
    let (app, engine) = (app.clone(), engine.clone());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(60)).await;
        let mut told = None;
        loop {
            let state = engine.snapshot();
            if state.onboarded && state.settings.check_updates && check(&app).await {
                let version = updates(app.state()).version;
                if version != told {
                    let text = format!(
                        "Eclipse {} is available. You find it under Settings, General.",
                        version.as_deref().unwrap_or_default()
                    );
                    engine.tell_news(&text);
                    told = version;
                }
            }
            tokio::time::sleep(DAY).await;
        }
    });
}

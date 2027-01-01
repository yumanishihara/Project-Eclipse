//! The desktop application: windows, tray, file dialogs and start-up.
//!
//! All decisions are made in `eclipse-core`. The web view can only call the commands
//! below. It never supplies a file path or an address to open.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eclipse_core::inference::llama::{runtime_file_name, LlamaFactory};
use eclipse_core::inference::manager::InferenceManager;
use eclipse_core::ui::{Snapshot, UiAction};
use eclipse_core::{
    engine::{DisputeResult, UI_CONTEXT},
    ipc, platform, registration, Engine,
};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_dialog::{DialogExt as _, MessageDialogKind};
use tauri_plugin_opener::OpenerExt as _;

const HIDDEN: &str = "--hidden";
const MODEL_PAGE: &str = "https://huggingface.co/models?library=gguf&search=Qwen3.5-4B";
const HELP_PAGE: &str = "https://github.com/yumanishihara/Project-Eclipse/blob/main/docs/desktop-guide.md";

type Core<'a> = State<'a, Arc<Engine>>;

#[tauri::command]
fn snapshot(engine: Core) -> Snapshot {
    engine.snapshot()
}

#[tauri::command]
fn dispatch(app: AppHandle, engine: Core, action: UiAction) -> Result<Snapshot, String> {
    let ids = matches!(
        action,
        UiAction::AddExtensionId { .. } | UiAction::RemoveExtensionId { .. } | UiAction::SetUpBrowser { .. }
    );
    engine.apply(action)?;
    if ids {
        register_host(&app, &engine)?;
    }
    Ok(engine.snapshot())
}

#[tauri::command]
async fn dispute(engine: Core<'_>, id: String, explanation: String) -> Result<DisputeResult, String> {
    engine.dispute(UI_CONTEXT, &id, &explanation).await.map_err(|error| error.to_string())
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum FileKind {
    Model,
    Runtime,
}

/// Returns false if the user closed the dialog.
#[tauri::command]
async fn choose_file(app: AppHandle, engine: Core<'_>, kind: FileKind) -> Result<bool, String> {
    let dialog = app.dialog().file();
    let dialog = match kind {
        FileKind::Model => dialog.set_title("Choose a GGUF model").add_filter("GGUF model", &["gguf"]),
        FileKind::Runtime if cfg!(windows) => {
            dialog.set_title("Choose llama-server.exe").add_filter("llama-server", &["exe"])
        }
        FileKind::Runtime => dialog.set_title("Choose llama-server"),
    };
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file())
        .await
        .map_err(|error| error.to_string())?;
    let Some(picked) = picked else { return Ok(false) };
    let path = picked.into_path().map_err(|error| error.to_string())?;
    match kind {
        FileKind::Model => engine.set_model_path(&path)?,
        FileKind::Runtime => engine.set_runtime_path(&path)?,
    }
    Ok(true)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Place {
    ModelPage,
    HelpPage,
    ExtensionFolder,
    FirefoxFolder,
    DataFolder,
}

#[tauri::command]
fn open_place(app: AppHandle, engine: Core, place: Place) -> Result<(), String> {
    let opener = app.opener();
    let folder = |path: PathBuf| {
        if !path.is_dir() {
            return Err("This folder is missing. Install Eclipse again.".to_string());
        }
        opener.open_path(path.to_string_lossy(), None::<&str>).map_err(|error| error.to_string())
    };
    match place {
        Place::ModelPage => opener.open_url(MODEL_PAGE, None::<&str>).map_err(|error| error.to_string()),
        Place::HelpPage => opener.open_url(HELP_PAGE, None::<&str>).map_err(|error| error.to_string()),
        Place::ExtensionFolder => folder(extension_dir(&app, "chrome-extension")),
        Place::FirefoxFolder => folder(extension_dir(&app, "firefox-extension")),
        Place::DataFolder => folder(engine.data_dir().to_path_buf()),
    }
}

/// Without a value the current state is returned unchanged.
#[tauri::command]
fn autostart(app: AppHandle, enabled: Option<bool>) -> Result<bool, String> {
    let launcher = app.autolaunch();
    match enabled {
        Some(true) => launcher.enable().map_err(|error| error.to_string())?,
        Some(false) => launcher.disable().map_err(|error| error.to_string())?,
        None => {}
    }
    launcher.is_enabled().map_err(|error| error.to_string())
}

#[tauri::command]
fn repair_connection(app: AppHandle, engine: Core) -> Result<(), String> {
    register_host(&app, &engine)
}

// Asynchronous, because creating a window in a synchronous command blocks on Windows.
#[tauri::command]
async fn open_settings(app: AppHandle) -> Result<(), String> {
    open_settings_window(&app).map_err(|error| error.to_string())
}

/// macOS shows its own question. The permission itself can only be given in System Settings.
#[tauri::command]
fn ask_for_title_access() {
    platform::ask_for_title_access();
}

#[tauri::command]
fn quit(app: AppHandle) {
    close(app);
}

fn extension_dir(app: &AppHandle, name: &str) -> PathBuf {
    let installed = app.path().resource_dir().unwrap_or_default().join(name);
    #[cfg(debug_assertions)]
    if !installed.is_dir() {
        let source = if name == "chrome-extension" { "../../chrome-extension" } else { "../build/firefox-extension" };
        return std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(source);
    }
    installed
}

fn register_host(_: &AppHandle, engine: &Engine) -> Result<(), String> {
    let host = std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.parent()?.join(registration::host_file_name())))
        .unwrap_or_default();
    registration::register(&host, engine.data_dir(), &engine.extra_extension_ids())
        .map_err(|error| format!("The browsers could not be connected to Eclipse: {error}"))
}

/// Windows exist only while they are open. Closing one ends its web view and frees its
/// memory; everything else runs in Rust and continues.
fn show_main(app: &AppHandle) {
    // Creating a window inside an event handler can block forever on Windows.
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = open_main_window(&app);
    });
}

fn open_main_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("main") {
        window.unminimize()?;
        window.show()?;
        return window.set_focus();
    }
    WebviewWindowBuilder::new(app, "main", WebviewUrl::App("index.html".into()))
        .title("Project Eclipse")
        .inner_size(420.0, 660.0)
        .min_inner_size(340.0, 480.0)
        .build()?;
    Ok(())
}

fn show_settings(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = open_settings_window(&app);
    });
}

fn open_settings_window(app: &AppHandle) -> tauri::Result<()> {
    if let Some(window) = app.get_webview_window("settings") {
        window.unminimize()?;
        return window.set_focus();
    }
    WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Project Eclipse settings")
        .inner_size(960.0, 720.0)
        .min_inner_size(640.0, 480.0)
        .center()
        .build()?;
    Ok(())
}

fn close(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        app.state::<Arc<Engine>>().close().await;
        // The browser needs a moment to receive the last policy.
        tokio::time::sleep(Duration::from_millis(250)).await;
        app.exit(0);
    });
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    let directory = platform::data_dir().ok_or("The data folder could not be determined.")?;
    let runtime = app.path().resource_dir()?.join("runtime").join(runtime_file_name());
    let manager =
        InferenceManager::new(Arc::new(LlamaFactory::new(Some(runtime))), Arc::new(platform::SystemMonitor::default()));
    let manager = Arc::new(manager.with_log(directory.join("ai.log")));
    manager.log_launch();
    let engine = Engine::open(&directory, manager)?;
    app.manage(engine.clone());

    let opener = handle.clone();
    let server = tauri::async_runtime::block_on(async {
        ipc::Server::bind(engine.clone(), Arc::new(move || show_main(&opener)))
    })?;
    tauri::async_runtime::spawn(server.run());
    tauri::async_runtime::spawn(engine.clone().run());
    if let Some(desktop) = platform::desktop() {
        tauri::async_runtime::spawn(engine.clone().monitor(desktop));
    }
    if let Err(message) = register_host(&handle, &engine) {
        engine.set_notice(message);
    }

    // A browser that was installed meanwhile has to learn about Eclipse too.
    let (watched, app_handle) = (engine.clone(), handle.clone());
    tauri::async_runtime::spawn(async move {
        let mut known = Vec::new();
        loop {
            let found = tauri::async_runtime::spawn_blocking(platform::installed_browsers).await.unwrap_or_default();
            if found != known {
                let _ = register_host(&app_handle, &watched);
                known = found.clone();
                watched.set_installed_browsers(found);
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });

    let mut changes = engine.changes();
    let events = handle.clone();
    tauri::async_runtime::spawn(async move {
        while changes.changed().await.is_ok() {
            let _ = events.emit("state-changed", ());
            // Several changes in quick succession lead to one update of the windows.
            tokio::time::sleep(Duration::from_millis(80)).await;
        }
    });

    // A schedule waits for a task, or an application was minimized: explain it.
    let mut attention = engine.attention();
    let window = handle.clone();
    tauri::async_runtime::spawn(async move {
        while attention.changed().await.is_ok() {
            show_main(&window);
        }
    });

    let menu = MenuBuilder::new(app)
        .item(&MenuItemBuilder::with_id("open", "Open Eclipse").build(app)?)
        .item(&MenuItemBuilder::with_id("settings", "Settings").build(app)?)
        .separator()
        .item(&MenuItemBuilder::with_id("quit", "Quit Eclipse").build(app)?)
        .build()?;
    let mut tray = TrayIconBuilder::with_id("eclipse")
        .tooltip("Project Eclipse")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => show_main(app),
            "settings" => show_settings(app),
            "quit" => close(app.clone()),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show_main(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;

    let mut indicator = engine.indicator();
    #[cfg(not(windows))]
    let tray = handle.clone();
    tauri::async_runtime::spawn(async move {
        while indicator.changed().await.is_ok() {
            let shown = indicator.borrow_and_update().clone();
            #[cfg(windows)]
            platform::show_indicator(shown.as_ref());
            // macOS shows the text next to the icon in the menu bar.
            #[cfg(not(windows))]
            if let Some(tray) = tray.tray_by_id("eclipse") {
                let _ = tray.set_title(shown.map(|shown| shown.text));
            }
        }
    });

    let hidden = std::env::args().any(|argument| argument == HIDDEN) && engine.snapshot().onboarded;
    if !hidden {
        open_main_window(&handle)?;
    }
    Ok(())
}

fn main() {
    let app = tauri::Builder::default()
        // Must be the first plugin. A second start only shows the existing window.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| show_main(app)))
        .plugin(tauri_plugin_autostart::Builder::new().args([HIDDEN]).app_name("Project Eclipse").build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![
            snapshot,
            dispatch,
            dispute,
            choose_file,
            open_place,
            autostart,
            repair_connection,
            open_settings,
            ask_for_title_access,
            quit
        ])
        .setup(|app| {
            setup(app).inspect_err(|error| {
                app.dialog()
                    .message(format!("Eclipse could not start.\n\n{error}"))
                    .title("Project Eclipse")
                    .kind(MessageDialogKind::Error)
                    .blocking_show();
            })
        })
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|_, event| {
            // The last window was closed. Eclipse keeps running in the notification area until
            // the user quits it there, in the menu of the window or by signing out.
            if let RunEvent::ExitRequested { api, code: None, .. } = event {
                api.prevent_exit();
            }
        }),
        Err(error) => {
            eprintln!("Eclipse could not start: {error}");
            std::process::exit(1);
        }
    }
}

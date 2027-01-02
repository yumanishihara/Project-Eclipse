//! The desktop application: windows, tray, file dialogs and start-up.
//!
//! All decisions are made in `eclipse-core`. The web view can only call the commands
//! below. It never supplies a file path or an address to open.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod updates;
mod windows;

use eclipse_core::inference::llama::{runtime_file_name, LlamaFactory};
use eclipse_core::inference::manager::InferenceManager;
use eclipse_core::ui::{Snapshot, UiAction};
use eclipse_core::{
    cleanup,
    engine::{DisputeResult, UI_CONTEXT},
    ipc, platform, registration, Engine,
};
use serde::Deserialize;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tauri::{AppHandle, Manager, RunEvent, State};
use tauri_plugin_autostart::ManagerExt as _;
use tauri_plugin_dialog::{DialogExt as _, MessageDialogKind};
use tauri_plugin_opener::OpenerExt as _;

const LICENSES: &str = concat!(include_str!("../../../../LICENSE"), "\n\n", include_str!("../../THIRD-PARTY.md"));
const HIDDEN: &str = "--hidden";
const MODEL_PAGE: &str = "https://huggingface.co/models?library=gguf&search=Qwen3.5-4B";
#[cfg(target_os = "macos")]
const PERMISSION_PAGE: &str = "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";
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
    let before = engine.snapshot();
    let first = matches!(action, UiAction::FinishOnboarding { consent: true })
        && !before.onboarded
        && before.tasks.is_empty()
        && before.schedules.is_empty();
    engine.apply(action)?;
    // Schedules need it. Whoever used Eclipse before has already decided about it.
    if first && !borrowed_place() {
        let _ = app.autolaunch().enable();
    }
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
    Application,
}

/// Nothing if the user closed the dialog. Only the name of an application is returned.
#[tauri::command]
async fn choose_file(app: AppHandle, engine: Core<'_>, kind: FileKind) -> Result<Option<String>, String> {
    let dialog = app.dialog().file();
    let dialog = match kind {
        FileKind::Model => dialog.set_title("Choose a GGUF model").add_filter("GGUF model", &["gguf"]),
        FileKind::Runtime if cfg!(windows) => {
            dialog.set_title("Choose llama-server.exe").add_filter("llama-server", &["exe"])
        }
        FileKind::Runtime => dialog.set_title("Choose llama-server"),
        FileKind::Application if cfg!(windows) => {
            dialog.set_title("Choose an application").add_filter("Application", &["exe"])
        }
        FileKind::Application if cfg!(target_os = "macos") => {
            dialog.set_title("Choose an application").add_filter("Application", &["app"]).set_directory("/Applications")
        }
        FileKind::Application => dialog.set_title("Choose an application"),
    };
    let picked = tauri::async_runtime::spawn_blocking(move || dialog.blocking_pick_file())
        .await
        .map_err(|error| error.to_string())?;
    let Some(picked) = picked else { return Ok(None) };
    let path = picked.into_path().map_err(|error| error.to_string())?;
    match kind {
        FileKind::Model => engine.set_model_path(&path)?,
        FileKind::Runtime => engine.set_runtime_path(&path)?,
        FileKind::Application => {
            return Ok(path.file_name().map(|name| name.to_string_lossy().into_owned()));
        }
    }
    Ok(Some(String::new()))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
enum Place {
    ModelPage,
    HelpPage,
    ExtensionFolder,
    FirefoxFolder,
    DataFolder,
    PermissionPage,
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
        // Inside an application, file dialogs of macOS do not show folders. Selected in Finder, the
        // folder can be dragged into the browser.
        Place::ExtensionFolder if cfg!(target_os = "macos") => {
            opener.reveal_item_in_dir(extension_dir(&app, "chrome-extension")).map_err(|error| error.to_string())
        }
        Place::ExtensionFolder => folder(extension_dir(&app, "chrome-extension")),
        Place::FirefoxFolder => folder(extension_dir(&app, "firefox-extension")),
        Place::DataFolder => folder(engine.data_dir().to_path_buf()),
        #[cfg(target_os = "macos")]
        Place::PermissionPage => opener.open_url(PERMISSION_PAGE, None::<&str>).map_err(|error| error.to_string()),
        #[cfg(not(target_os = "macos"))]
        Place::PermissionPage => Err("Only macOS has this permission.".into()),
    }
}

/// Without a value the current state is returned unchanged.
#[tauri::command]
fn autostart(app: AppHandle, enabled: Option<bool>) -> Result<bool, String> {
    let launcher = app.autolaunch();
    match enabled {
        Some(true) if borrowed_place() => return Err(MOVE_FIRST.into()),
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

#[tauri::command]
async fn installed_apps() -> Vec<platform::InstalledApp> {
    tauri::async_runtime::spawn_blocking(platform::installed_apps).await.unwrap_or_default()
}

#[tauri::command]
fn licenses() -> &'static str {
    LICENSES
}

/// macOS shows its own question. The permission itself can only be given in System Settings.
#[tauri::command]
fn ask_for_title_access() {
    platform::ask_for_title_access();
}

/// The downloaded file that Eclipse was installed from.
#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct SetupFile {
    name: String,
    folder: String,
    bytes: Option<u64>,
}

async fn find_setup_file(app: &AppHandle) -> Option<cleanup::SetupFile> {
    // Opened from the disk image, Eclipse still needs it.
    if borrowed_place() {
        return None;
    }
    let data = app.state::<Arc<Engine>>().data_dir().to_path_buf();
    let program = std::env::current_exe().ok()?.parent()?.to_path_buf();
    tauri::async_runtime::spawn_blocking(move || cleanup::setup_file(&[&program, &data])).await.ok().flatten()
}

#[tauri::command]
async fn setup_file(app: AppHandle) -> Option<SetupFile> {
    let found = find_setup_file(&app).await?;
    Some(SetupFile {
        name: found.path.file_name()?.to_string_lossy().into_owned(),
        folder: found.path.parent()?.to_string_lossy().into_owned(),
        bytes: found.bytes,
    })
}

/// Looks for it again, so that the window can never name another file.
#[tauri::command]
async fn delete_setup_file(app: AppHandle) -> Result<(), String> {
    let found = find_setup_file(&app).await.ok_or("The file is not there any more. Nothing was deleted.")?;
    let deleted = tauri::async_runtime::spawn_blocking(move || cleanup::delete(&found)).await;
    deleted.map_err(|error| error.to_string())?
}

/// What an update and finished downloads left behind. Until the setup is finished, everything stays
/// that could still be needed. An interrupted cleanup is repeated at the next start.
fn clean_up(engine: &Arc<Engine>) {
    let engine = engine.clone();
    tauri::async_runtime::spawn(async move {
        // The installer that started Eclipse may still be closing.
        tokio::time::sleep(Duration::from_secs(20)).await;
        if engine.snapshot().setup.finished {
            let _ = tauri::async_runtime::spawn_blocking(move || {
                cleanup::after_update();
                engine.tidy_downloads();
            })
            .await;
        }
    });
}

/// The setup is over: its window closes, which ends everything in it, and the chatbar opens.
#[tauri::command]
fn begin_using(app: AppHandle, engine: Core) -> Result<(), String> {
    engine.apply(UiAction::FinishSetup {})?;
    clean_up(&engine);
    windows::open(&app);
    windows::close_settings(&app);
    Ok(())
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

const MOVE_FIRST: &str = "Move Eclipse to the Applications folder and open it there. From its current place, \
                          browsers and macOS could not find it again.";

/// Opened from the disk image, or where macOS runs a downloaded application that was never moved.
/// Both places disappear.
fn borrowed_place() -> bool {
    let place = std::env::current_exe().unwrap_or_default();
    cfg!(target_os = "macos") && is_borrowed(&place.to_string_lossy())
}

fn is_borrowed(place: &str) -> bool {
    place.contains("/AppTranslocation/") || place.starts_with("/Volumes/Eclipse")
}

fn register_host(_: &AppHandle, engine: &Engine) -> Result<(), String> {
    if borrowed_place() {
        return Err(MOVE_FIRST.into());
    }
    let host = std::env::current_exe()
        .ok()
        .and_then(|path| Some(path.parent()?.join(registration::host_file_name())))
        .unwrap_or_default();
    registration::register(&host, engine.data_dir(), &engine.extra_extension_ids())
        .map_err(|error| format!("The browsers could not be connected to Eclipse: {error}"))
}

/// Until version 0.4.1, the entry for starting at sign-in had the name "Project Eclipse".
#[cfg(target_os = "macos")]
fn replace_earlier_start(app: &AppHandle) {
    let Ok(home) = app.path().home_dir() else { return };
    let earlier = home.join("Library/LaunchAgents/Project Eclipse.plist");
    if earlier.is_file() && !borrowed_place() && app.autolaunch().enable().is_ok() {
        let _ = std::fs::remove_file(earlier);
    }
}

static CLOSING: AtomicBool = AtomicBool::new(false);

/// Ends every restriction and the model.
async fn release(app: &AppHandle) {
    let Some(engine) = app.try_state::<Arc<Engine>>() else { return };
    engine.close().await;
    // The browser needs a moment to receive the last policy.
    tokio::time::sleep(Duration::from_millis(250)).await;
}

/// Every ordinary way to quit leads here: the menus, Command-Q, the chatbar and the Dock. Updates
/// have the same condition. Nothing holds up the system or the end of the process by force.
fn close(app: AppHandle) {
    if !app.state::<Arc<Engine>>().can_quit() {
        windows::explain(&app, "quit", "Eclipse can be quit when the focus session is over.");
        return;
    }
    if CLOSING.swap(true, Ordering::SeqCst) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        release(&app).await;
        app.exit(0);
    });
}

/// The menu at the top of the screen. Without "Edit", the usual keys for copying would not work.
/// "Quit" has to be an item of Eclipse: the one of macOS ends a program at once.
#[cfg(target_os = "macos")]
fn app_menu(app: &AppHandle) -> tauri::Result<tauri::menu::Menu<tauri::Wry>> {
    use tauri::menu::{MenuBuilder, MenuItemBuilder, SubmenuBuilder};
    let item = |id, text, keys| MenuItemBuilder::with_id(id, text).accelerator(keys).build(app);
    let eclipse = SubmenuBuilder::new(app, "Eclipse")
        .about(None)
        .separator()
        .item(&item("settings", "Settings…", "Cmd+,")?)
        .separator()
        .hide()
        .hide_others()
        .show_all()
        .separator()
        .item(&item("quit", "Quit Eclipse", "Cmd+Q")?)
        .build()?;
    let edit = SubmenuBuilder::new(app, "Edit").undo().redo().separator().cut().copy().paste().select_all().build()?;
    let window = SubmenuBuilder::new(app, "Window")
        .item(&item("open", "Open Eclipse", "Cmd+N")?)
        .separator()
        .minimize()
        .close_window()
        .build()?;
    MenuBuilder::new(app).items(&[&eclipse, &edit, &window]).build()
}

fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let handle = app.handle().clone();
    platform::stay_responsive();
    let directory = platform::data_dir().ok_or("The data folder could not be determined.")?;
    let runtime = app.path().resource_dir()?.join("runtime").join(runtime_file_name());
    let manager =
        InferenceManager::new(Arc::new(LlamaFactory::new(Some(runtime))), Arc::new(platform::SystemMonitor::default()));
    let manager = Arc::new(manager.with_log(directory.join("ai.log")));
    manager.log_launch();
    let engine = Engine::open(&directory, manager)?;
    app.manage(engine.clone());
    app.manage(windows::Stage::default());
    app.manage(updates::Updates::default());

    let opener = handle.clone();
    let server = tauri::async_runtime::block_on(async {
        ipc::Server::bind(engine.clone(), Arc::new(move || windows::open(&opener)))
    })?;
    tauri::async_runtime::spawn(server.run());
    tauri::async_runtime::spawn(engine.clone().run());
    if let Some(desktop) = platform::desktop() {
        tauri::async_runtime::spawn(engine.clone().monitor(desktop));
    }
    if let Err(message) = register_host(&handle, &engine) {
        engine.set_notice(message);
    }
    #[cfg(target_os = "macos")]
    replace_earlier_start(&handle);
    // Starting at sign-in remembers a place, which changes when the application is moved.
    #[cfg(target_os = "macos")]
    if !borrowed_place() && handle.autolaunch().is_enabled().unwrap_or(false) {
        let _ = handle.autolaunch().enable();
    }

    // A browser that was installed meanwhile has to learn about Eclipse too.
    let (watched, app_handle) = (engine.clone(), handle.clone());
    tauri::async_runtime::spawn(async move {
        let mut known = Default::default();
        loop {
            let look = || (platform::installed_browsers(), platform::host_folders());
            let found = tauri::async_runtime::spawn_blocking(look).await.unwrap_or_default();
            if found != known {
                let _ = register_host(&app_handle, &watched);
                known = found.clone();
                watched.set_installed_browsers(found.0);
            }
            tokio::time::sleep(Duration::from_secs(60)).await;
        }
    });

    windows::tray(&handle)?;
    #[cfg(target_os = "macos")]
    {
        let (app, engine) = (handle.clone(), engine.clone());
        let asked = platform::ask_before_quitting(move || {
            let allowed = CLOSING.load(Ordering::SeqCst) || engine.can_quit();
            if !allowed {
                close(app.clone());
            }
            allowed
        });
        if !asked {
            eprintln!("macOS does not ask Eclipse before quitting it.");
        }
    }
    let hidden = std::env::args().any(|argument| argument == HIDDEN);
    #[cfg(target_os = "macos")]
    windows::show_in_dock(&handle, false);
    let setup = engine.snapshot().setup;
    if !setup.finished && !setup.postponed {
        // Continues where it was, also after the computer was restarted.
        windows::show_settings(&handle, "");
    } else if !hidden {
        windows::open(&handle);
    }
    clean_up(&engine);
    windows::follow(&handle, &engine);
    updates::look_daily(&handle, &engine);
    Ok(())
}

#[cfg(not(target_os = "macos"))]
fn on_mac_event(_: &AppHandle, _: RunEvent) {}

#[cfg(target_os = "macos")]
fn on_mac_event(app: &AppHandle, event: RunEvent) {
    match event {
        // Opened again in Finder, the Dock or by the extension while it is running.
        RunEvent::Reopen { .. } => windows::open(app),
        RunEvent::WindowEvent { event: tauri::WindowEvent::Destroyed, label, .. } if label == "settings" => {
            windows::show_in_dock(app, false);
        }
        // "Quit" in the Dock outside of a session, and signing out. Restrictions must end there too.
        RunEvent::Exit if !CLOSING.swap(true, Ordering::SeqCst) => {
            let limit = Duration::from_secs(3);
            let _ = tauri::async_runtime::block_on(async { tokio::time::timeout(limit, release(app)).await });
        }
        _ => {}
    }
}

fn main() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "macos")]
    let builder = builder.menu(app_menu);
    let app = builder
        // Must be the first plugin. A second start only shows the existing window.
        .plugin(tauri_plugin_single_instance::init(|app, _, _| windows::open(app)))
        .plugin(tauri_plugin_autostart::Builder::new().args([HIDDEN]).app_name("Eclipse").build())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            snapshot,
            dispatch,
            dispute,
            choose_file,
            open_place,
            autostart,
            repair_connection,
            ask_for_title_access,
            installed_apps,
            licenses,
            setup_file,
            delete_setup_file,
            begin_using,
            quit,
            windows::resize_bar,
            windows::resize_session,
            windows::drag_session,
            windows::show_message,
            windows::message,
            windows::open_settings,
            windows::settings_page,
            updates::updates,
            updates::check_updates,
            updates::download_update,
            updates::install_update
        ])
        .setup(|app| {
            setup(app).inspect_err(|error| {
                app.dialog()
                    .message(format!("Eclipse could not start.\n\n{error}"))
                    .title("Eclipse")
                    .kind(MessageDialogKind::Error)
                    .blocking_show();
            })
        })
        .build(tauri::generate_context!());
    match app {
        Ok(app) => app.run(|app, event| match event {
            // The last window was closed. Eclipse keeps running in the notification area or menu
            // bar until the user quits it there, in the menu of the window or by signing out.
            RunEvent::ExitRequested { api, code: None, .. } => api.prevent_exit(),
            // Alt+F4 in the chatbar. Only Eclipse itself removes its windows, except for the settings.
            RunEvent::WindowEvent { label, event: tauri::WindowEvent::CloseRequested { api, .. }, .. }
                if label != "settings" =>
            {
                api.prevent_close();
            }
            _ => on_mac_event(app, event),
        }),
        Err(error) => {
            eprintln!("Eclipse could not start: {error}");
            std::process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_borrowed;

    #[test]
    fn places_that_disappear_are_recognized() {
        let inside = "Eclipse.app/Contents/MacOS/eclipse-desktop";
        for place in ["/private/var/folders/x/T/AppTranslocation/1/d/", "/Volumes/Eclipse/", "/Volumes/Eclipse 1/"] {
            assert!(is_borrowed(&format!("{place}{inside}")), "{place}");
        }
        for place in ["/Applications/", "/Users/user/Applications/", "/Volumes/Data/Applications/"] {
            assert!(!is_borrowed(&format!("{place}{inside}")), "{place}");
        }
    }
}

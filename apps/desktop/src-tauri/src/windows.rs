//! Which windows exist, where they are and when they appear.
//!
//! `bar` holds the chevron or the chatbar and stays open. `settings` exists only while the user
//! needs it. `shade` covers each screen until there is a task, `session` shows the task and
//! its time, and `message` the state of a check. The last three never take the focus.

use crate::close;
use eclipse_core::engine::Indicator;
use eclipse_core::ui::{Snapshot, UiAction};
use eclipse_core::{platform, Engine};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use tauri::menu::{MenuBuilder, MenuItem, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::window::{Effect, EffectState, EffectsBuilder};
use tauri::{
    AppHandle, Emitter, Manager, Monitor, PhysicalPosition, PhysicalSize, State, Theme, WebviewUrl,
    WebviewWindowBuilder, Wry,
};

/// Showing a hidden window would take the focus, so it is moved away instead.
const AWAY: PhysicalPosition<i32> = PhysicalPosition::new(-20_000, -20_000);
const MARGIN: f64 = 16.0;
/// Below the window of the chevron. With the space inside, `.bar` in `style.css`, the chevron is 4
/// above the taskbar or Dock, and the chatbar 8.
const BAR_GAP: f64 = 2.0;
const MESSAGE: (f64, f64) = (260.0, 300.0);
/// How long its window stays ready for the next one.
const MESSAGE_KEPT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    kind: String,
    text: String,
}

#[derive(Default)]
struct Inner {
    bar: (f64, f64),
    session: (f64, f64),
    /// The lower right corner of the session window, if the user has moved it.
    corner: Option<PhysicalPosition<i32>>,
    /// From the cursor to that corner, since the user took hold of it.
    held: Option<PhysicalPosition<i32>>,
    /// The letters of the notice about a running check, if there is one.
    notice: Option<usize>,
    /// Another application fills the screen.
    fullscreen: bool,
    message: Option<Message>,
    message_ended: Option<Instant>,
    /// The chatbar opens as soon as its window exists.
    open: bool,
    page: String,
    state: Option<Snapshot>,
    theme: Option<eclipse_core::model::Appearance>,
    /// Of the tray icon: the session and quitting.
    items: Option<(MenuItem<Wry>, MenuItem<Wry>)>,
}

#[derive(Default)]
pub struct Stage(Mutex<Inner>);

impl Stage {
    /// Only for reading and writing the fields. Menus, the tray icon and windows wait for the main
    /// thread, which takes this lock too, so nothing of them may be used while it is held.
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.0.lock().unwrap_or_else(|error| error.into_inner())
    }
}

/// The primary screen, or any other if the system does not name one.
fn screen(app: &AppHandle) -> Option<Monitor> {
    app.primary_monitor().ok().flatten().or_else(|| app.available_monitors().ok()?.into_iter().next())
}

fn pixels((width, height): (f64, f64), scale: f64) -> PhysicalSize<u32> {
    PhysicalSize::new((width * scale).ceil() as u32, (height * scale).ceil() as u32)
}

/// Without a frame, always visible, and not in the taskbar.
fn surface<'a>(app: &'a AppHandle, label: &str, page: &str) -> WebviewWindowBuilder<'a, Wry, AppHandle> {
    WebviewWindowBuilder::new(app, label, WebviewUrl::App(page.into()))
        .title("Eclipse")
        .decorations(false)
        .transparent(true)
        .shadow(false)
        .resizable(false)
        .always_on_top(true)
        .visible_on_all_workspaces(true)
        .skip_taskbar(true)
        .focused(false)
        .accept_first_mouse(true)
        .position(f64::from(AWAY.x), f64::from(AWAY.y))
        .inner_size(10.0, 10.0)
}

// ----- Chevron and chatbar -----

fn place_bar(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window("bar") else { return Ok(()) };
    let (size, away) = {
        let inner = app.state::<Stage>();
        let inner = inner.lock();
        (inner.bar, inner.fullscreen || inner.bar.0 < 1.0)
    };
    let Some(screen) = screen(app).filter(|_| !away) else { return window.set_position(AWAY) };
    let (area, scale) = (screen.work_area(), screen.scale_factor());
    let size = pixels(size, scale);
    window.set_size(size)?;
    window.set_position(PhysicalPosition::new(
        area.position.x + (area.size.width as i32 - size.width as i32) / 2,
        area.position.y + area.size.height as i32 - size.height as i32 - (BAR_GAP * scale) as i32,
    ))
}

#[tauri::command]
pub async fn resize_bar(
    app: AppHandle,
    stage: State<'_, Stage>,
    width: f64,
    height: f64,
    focus: bool,
) -> Result<(), String> {
    stage.lock().bar = (width.clamp(0.0, 4000.0), height.clamp(0.0, 4000.0));
    let place = || {
        place_bar(&app)?;
        match app.get_webview_window("bar") {
            Some(window) if focus => window.set_focus(),
            _ => Ok(()),
        }
    };
    place().map_err(|error| error.to_string())
}

/// Opens the chatbar, or the setup if that is not done yet.
pub fn open(app: &AppHandle) {
    let state = app.state::<Arc<Engine>>().snapshot();
    if !state.onboarded || !(state.setup.finished || state.setup.postponed) {
        show_settings(app, "");
    } else if app.get_webview_window("bar").is_some() {
        let _ = app.emit("open-bar", ());
    } else {
        app.state::<Stage>().lock().open = true;
    }
}

// ----- Result of a check -----

/// Runs on the main thread, so that messages keep their order.
#[tauri::command]
pub fn show_message(app: AppHandle, message: Option<Message>) {
    present(&app, message);
}

/// Says for a few seconds why something did not happen. A check that is running is shown again.
pub fn explain(app: &AppHandle, kind: &str, text: &str) {
    let notice = Some(Message { kind: kind.into(), text: text.into() });
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let current = || app.state::<Stage>().lock().message.clone();
        let before = current();
        if before == notice {
            return;
        }
        present(&app, notice.clone());
        tokio::time::sleep(Duration::from_secs(4)).await;
        if current() == notice {
            present(&app, before.filter(|message| message.kind == "loading"));
        }
    });
}

fn present(app: &AppHandle, message: Option<Message>) {
    {
        let stage = app.state::<Stage>();
        let mut inner = stage.lock();
        inner.message_ended = message.is_none().then(Instant::now);
        inner.message = message;
    }
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _ = place_message(&app);
        let _ = app.emit("message-changed", ());
    });
}

/// Brings the window in line with the message of this moment, whatever was asked for before.
fn place_message(app: &AppHandle) -> tauri::Result<()> {
    // Creating a window takes a while. Without this, a second message would create a second window
    // meanwhile, and nothing would ever close the first. The main thread never waits for it.
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _alone = ONE_AT_A_TIME.lock().unwrap_or_else(|error| error.into_inner());
    let stage = app.state::<Stage>();
    let shown = || stage.lock().message.is_some();
    let window = match app.get_webview_window("message") {
        Some(window) => window,
        None if shown() => surface(app, "message", "message.html").focusable(false).build()?,
        None => return Ok(()),
    };
    if !shown() {
        let expired = stage.lock().message_ended.is_none_or(|ended| ended.elapsed() > MESSAGE_KEPT);
        return if expired { window.destroy() } else { window.set_position(AWAY) };
    }
    let Some(screen) = screen(app) else { return window.set_position(AWAY) };
    let (area, size) = (screen.work_area(), pixels(MESSAGE, screen.scale_factor()));
    window.set_size(size)?;
    window.set_position(PhysicalPosition::new(
        area.position.x + (area.size.width as i32 - size.width as i32) / 2,
        area.position.y + (area.size.height as i32 - size.height as i32) / 2,
    ))
}

#[tauri::command]
pub fn message(stage: State<Stage>) -> Option<Message> {
    stage.lock().message.clone()
}

// ----- Task and remaining time -----

/// The lower right corner for the session window: at the edge of the work area, or above the notice
/// of a running check.
fn usual_corner(screen: &Monitor, notice: Option<usize>) -> PhysicalPosition<i32> {
    let (area, scale) = (screen.work_area(), screen.scale_factor());
    PhysicalPosition::new(
        area.position.x + area.size.width as i32 - (MARGIN * scale) as i32,
        area.position.y + area.size.height as i32 - ((MARGIN + notice.map_or(0.0, notice_room)) * scale) as i32,
    )
}

/// The height of a notice with this many letters, and a gap. It is 320 wide, as in
/// `windows_indicator.rs`, which has room for at least 42 letters in a line.
fn notice_room(letters: usize) -> f64 {
    20.0 + 19.0 * letters.div_ceil(42).max(1) as f64 + 8.0
}

fn contains(screen: &Monitor, corner: PhysicalPosition<i32>) -> bool {
    let (place, size) = (screen.position(), screen.size());
    (place.x + 1..=place.x + size.width as i32).contains(&corner.x)
        && (place.y + 1..=place.y + size.height as i32).contains(&corner.y)
}

/// Only the user moves the corner, by dragging. Where the window is at the moment says nothing,
/// because systems move windows with a delay.
fn place_session(app: &AppHandle) -> tauri::Result<()> {
    let Some(window) = app.get_webview_window("session") else { return Ok(()) };
    let (size, chosen, notice, away) = {
        let inner = app.state::<Stage>();
        let inner = inner.lock();
        (inner.session, inner.corner, inner.notice, inner.fullscreen || inner.session.0 < 1.0)
    };
    let Some(primary) = screen(app).filter(|_| !away) else { return window.set_position(AWAY) };
    let screens = app.available_monitors()?;
    // A screen can be gone since.
    let found = chosen.and_then(|corner| Some((corner, screens.iter().find(|screen| contains(screen, corner))?)));
    let (corner, scale) = found
        .map(|(corner, screen)| (corner, screen.scale_factor()))
        .unwrap_or_else(|| (usual_corner(&primary, notice), primary.scale_factor()));
    let size = pixels(size, scale);
    window.set_size(size)?;
    // It grows to the left and keeps its right edge.
    window.set_position(PhysicalPosition::new(corner.x - size.width as i32, corner.y - size.height as i32))
}

/// The user holds the session window. Runs on the main thread, so that the steps keep their order.
/// `grab` begins it: how far the cursor was from the right and the lower edge, in pixels. The page
/// knows that exactly, while the cursor has already moved on when this runs.
#[tauri::command]
pub fn drag_session(app: AppHandle, stage: State<Stage>, grab: Option<(f64, f64)>) -> Result<(), String> {
    if let Some((right, bottom)) = grab {
        let pixels = |value: f64| value.round().clamp(0.0, 10_000.0) as i32;
        stage.lock().held = Some(PhysicalPosition::new(pixels(right), pixels(bottom)));
        return Ok(());
    }
    let drag = || {
        let cursor = app.cursor_position()?;
        let cursor = PhysicalPosition::new(cursor.x as i32, cursor.y as i32);
        let (held, size) = {
            let inner = stage.lock();
            (inner.held, inner.session)
        };
        let screens = app.available_monitors()?;
        let below = screens.iter().find(|screen| contains(screen, cursor));
        let (Some(held), Some(screen)) = (held, below) else { return Ok(()) };
        // The whole box stays on the screen with the cursor.
        let (area, size) = (screen.work_area(), pixels(size, screen.scale_factor()));
        let within = |value: i32, start: i32, length: u32, own: u32| {
            value.min(start + length as i32).max(start + own.min(length) as i32)
        };
        stage.lock().corner = Some(PhysicalPosition::new(
            within(cursor.x + held.x, area.position.x, area.size.width, size.width),
            within(cursor.y + held.y, area.position.y, area.size.height, size.height),
        ));
        place_session(&app)
    };
    drag().map_err(|error: tauri::Error| error.to_string())
}

#[tauri::command]
pub async fn resize_session(app: AppHandle, stage: State<'_, Stage>, width: f64, height: f64) -> Result<(), String> {
    stage.lock().session = (width.clamp(0.0, 4000.0), height.clamp(0.0, 1000.0));
    place_session(&app).map_err(|error| error.to_string())
}

// ----- Settings -----

/// Eclipse is in the Dock and has a menu only while the settings are open.
#[cfg(target_os = "macos")]
pub fn show_in_dock(app: &AppHandle, shown: bool) {
    use tauri::ActivationPolicy::{Accessory, Regular};
    let _ = app.set_activation_policy(if shown { Regular } else { Accessory });
}

/// Creating a window inside an event handler can block forever on Windows.
pub fn show_settings(app: &AppHandle, page: &str) {
    let (app, page) = (app.clone(), page.to_string());
    tauri::async_runtime::spawn(async move {
        let _ = open_settings_window(&app, page);
    });
}

pub fn close_settings(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("settings") {
        let _ = window.close();
    }
}

/// Small or strongly scaled screens have less room than the usual size, even more so with a Dock.
fn fitting(app: &AppHandle, width: f64, height: f64) -> (f64, f64) {
    const TITLE_BAR: f64 = 40.0;
    let Some(screen) = screen(app) else { return (width, height) };
    let room = screen.work_area().size.to_logical::<f64>(screen.scale_factor());
    (width.min(room.width), height.min(room.height - TITLE_BAR))
}

fn open_settings_window(app: &AppHandle, page: String) -> tauri::Result<()> {
    #[cfg(target_os = "macos")]
    show_in_dock(app, true);
    app.state::<Stage>().lock().page = page;
    if let Some(window) = app.get_webview_window("settings") {
        window.unminimize()?;
        app.emit("settings-page", ())?;
        return window.set_focus();
    }
    let (width, height) = fitting(app, 960.0, 720.0);
    let window = WebviewWindowBuilder::new(app, "settings", WebviewUrl::App("settings.html".into()))
        .title("Eclipse Settings")
        .inner_size(width, height)
        .min_inner_size(640.0, 480.0)
        .center()
        .build()?;
    // Without a window, Eclipse was not an active application of macOS.
    if cfg!(target_os = "macos") {
        window.set_focus()?;
    }
    Ok(())
}

// Asynchronous, because creating a window in a synchronous command blocks on Windows.
#[tauri::command]
pub async fn open_settings(app: AppHandle, page: String) -> Result<(), String> {
    open_settings_window(&app, page).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn settings_page(stage: State<Stage>) -> String {
    std::mem::take(&mut stage.lock().page)
}

// ----- Everything that follows from the state -----

/// Covers all screens except for the taskbar. The system blurs what is behind, where it can.
fn cover(app: &AppHandle) -> tauri::Result<()> {
    let first = screen(app).map(|screen| *screen.position());
    for (index, screen) in app.available_monitors()?.into_iter().enumerate() {
        let label = format!("shade-{index}");
        if app.get_webview_window(&label).is_some() {
            continue;
        }
        let page = if Some(*screen.position()) == first { "shade.html?first" } else { "shade.html" };
        let effects = EffectsBuilder::new().effects([Effect::Acrylic, Effect::FullScreenUI]).state(EffectState::Active);
        let window = surface(app, &label, page).focusable(false).effects(effects.build()).build()?;
        window.set_size(screen.work_area().size)?;
        window.set_position(screen.work_area().position)?;
    }
    // The chatbar stays above.
    if let Some(bar) = app.get_webview_window("bar") {
        bar.set_always_on_top(false)?;
        bar.set_always_on_top(true)?;
    }
    Ok(())
}

fn uncover(app: &AppHandle) -> tauri::Result<()> {
    let windows = app.webview_windows();
    windows.iter().filter(|(label, _)| label.starts_with("shade-")).try_for_each(|(_, window)| window.destroy())
}

fn is_covered(state: &Snapshot) -> bool {
    state.onboarded && state.gate.as_ref().is_some_and(|gate| gate.covered)
}

fn arrange(app: &AppHandle, state: &Snapshot) -> tauri::Result<()> {
    let stage = app.state::<Stage>();
    // First, so that a problem with a window never leaves a wrong menu.
    let items = stage.lock().items.clone();
    if let Some((stop, quit)) = items {
        let scheduled = state.gate.as_ref().is_some_and(|gate| !gate.open);
        stop.set_enabled(state.session.is_some() || scheduled)?;
        stop.set_text(if scheduled { "Skip this session" } else { "End session" })?;
        quit.set_enabled(state.can_quit)?;
        quit.set_text(if state.can_quit { "Quit Eclipse" } else { "Quit Eclipse (after the focus session)" })?;
    }
    paint(app, &stage, state);
    let bar = app.get_webview_window("bar").is_some();
    if state.onboarded && !bar {
        let open = std::mem::take(&mut stage.lock().open);
        surface(app, "bar", if open { "bar.html?open" } else { "bar.html" }).build()?;
    }
    if is_covered(state) {
        cover(app)?;
    } else {
        uncover(app)?;
    }
    // macOS shows the time in the menu bar.
    let wanted = !cfg!(target_os = "macos") && state.session.is_some() && state.settings.session_indicator;
    match app.get_webview_window("session") {
        None if wanted => {
            stage.lock().session = (0.0, 0.0);
            surface(app, "session", "session.html").focusable(false).build()?;
        }
        Some(window) if !wanted => window.destroy()?,
        _ => {}
    }
    Ok(())
}

/// Title bars and the notice of Windows follow the appearance that was chosen.
fn paint(app: &AppHandle, stage: &Stage, state: &Snapshot) {
    use eclipse_core::model::Appearance::{Dark, Light, System};
    let chosen = state.settings.appearance;
    if stage.lock().theme.replace(chosen) != Some(chosen) {
        app.set_theme(match chosen {
            System => None,
            Light => Some(Theme::Light),
            Dark => Some(Theme::Dark),
        });
    }
    #[cfg(windows)]
    {
        let window = app.webview_windows().into_values().next();
        let system = || window.and_then(|window| window.theme().ok()) == Some(Theme::Dark);
        platform::set_dark(chosen == Dark || (chosen == System && system()));
    }
}

/// What changes without an event: the time, other applications and the screens.
fn tick(app: &AppHandle, indicator: Option<&Indicator>) -> tauri::Result<()> {
    let stage = app.state::<Stage>();
    let expired = {
        let mut inner = stage.lock();
        let covered = inner.state.as_ref().is_some_and(is_covered);
        let fullscreen = platform::fullscreen() && !covered;
        inner.fullscreen = fullscreen;
        inner.message_ended.is_some_and(|ended| ended.elapsed() > MESSAGE_KEPT)
    };
    if expired {
        place_message(app)?;
    }
    // The taskbar or the resolution can change too.
    place_session(app)?;
    place_bar(app)?;
    if cfg!(target_os = "macos") {
        show_in_menu_bar(app, indicator)?;
    }
    Ok(())
}

/// Minutes and seconds, with hours only if there are any.
fn countdown(milliseconds: i64) -> String {
    let seconds = (milliseconds.max(0) + 999) / 1000;
    match seconds / 3600 {
        0 => format!("{:02}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds / 60 % 60, seconds % 60),
    }
}

fn shortened(text: &str, most: usize) -> String {
    if text.chars().count() <= most {
        return text.into();
    }
    format!("{}…", text.chars().take(most - 1).collect::<String>().trim_end())
}

/// The text next to the icon in the menu bar: what is being checked, otherwise the remaining time.
fn menu_bar_text(state: &Snapshot, notice: Option<&Indicator>, now: i64) -> Option<String> {
    if let Some(notice) = notice {
        return Some(notice.text.clone());
    }
    let session = state.session.as_ref().filter(|_| state.settings.session_indicator)?;
    let time = countdown(session.ends_at? - now);
    let task = state.tasks.iter().find(|task| task.active).filter(|_| state.settings.timer_with_task);
    Some(match task {
        Some(task) => {
            let name = if task.summary.is_empty() { &task.title } else { &task.summary };
            format!("{} {time}", shortened(name, 24))
        }
        None => time,
    })
}

fn show_in_menu_bar(app: &AppHandle, indicator: Option<&Indicator>) -> tauri::Result<()> {
    let Some(tray) = app.tray_by_id("eclipse") else { return Ok(()) };
    let state = app.state::<Stage>().lock().state.clone();
    let Some(state) = &state else { return Ok(()) };
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    tray.set_title(menu_bar_text(state, indicator, now.as_millis() as i64))?;
    let task = state.session.as_ref().and_then(|_| state.tasks.iter().find(|task| task.active));
    tray.set_tooltip(Some(task.map_or("Eclipse", |task| task.title.as_str())))
}

/// Keeps all windows up to date. Only this task creates and closes them, except for the settings
/// and messages.
pub fn follow(app: &AppHandle, engine: &Arc<Engine>) {
    let (app, engine) = (app.clone(), engine.clone());
    let (mut changes, mut attention, mut indicator) = (engine.changes(), engine.attention(), engine.indicator());
    tauri::async_runtime::spawn(async move {
        let mut second = tokio::time::interval(Duration::from_secs(1));
        second.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        changes.mark_changed();
        loop {
            tokio::select! {
                changed = changes.changed() => {
                    if changed.is_err() {
                        return;
                    }
                    changes.borrow_and_update();
                    let state = engine.snapshot();
                    let _ = arrange(&app, &state);
                    app.state::<Stage>().lock().state = Some(state);
                    let _ = app.emit("state-changed", ());
                    // Several changes in quick succession lead to one update of the windows.
                    tokio::time::sleep(Duration::from_millis(80)).await;
                }
                // Something was blocked: explain it and ask for the reason.
                Ok(()) = attention.changed() => open(&app),
                Ok(()) = indicator.changed() => {
                    let letters = indicator.borrow().as_ref().map(|notice| notice.text.chars().count());
                    app.state::<Stage>().lock().notice = letters;
                    let _ = place_session(&app);
                    #[cfg(windows)]
                    platform::show_indicator(indicator.borrow_and_update().as_ref());
                    #[cfg(target_os = "macos")]
                    let _ = show_in_menu_bar(&app, indicator.borrow_and_update().clone().as_ref());
                }
                _ = second.tick() => {
                    let shown = indicator.borrow().clone();
                    let _ = tick(&app, shown.as_ref());
                }
            }
        }
    });
}

/// The way to everything important that works even if a window does not.
pub fn tray(app: &AppHandle) -> tauri::Result<()> {
    let stop = MenuItemBuilder::with_id("stop", "End session").enabled(false).build(app)?;
    let quit = MenuItemBuilder::with_id("quit", "Quit Eclipse").build(app)?;
    let menu = MenuBuilder::new(app)
        .item(&MenuItemBuilder::with_id("open", "Open Eclipse").build(app)?)
        .item(&MenuItemBuilder::with_id("settings", "Settings").build(app)?)
        .item(&stop)
        .separator()
        .item(&quit)
        .build()?;
    app.state::<Stage>().lock().items = Some((stop, quit));
    let mut tray = TrayIconBuilder::with_id("eclipse")
        .tooltip("Eclipse")
        .menu(&menu)
        .show_menu_on_left_click(false)
        // Also receives the events of the menu at the top of the screen on macOS.
        .on_menu_event(|app, event| match event.id().as_ref() {
            "open" => open(app),
            "settings" => show_settings(app, ""),
            "stop" => {
                let _ = app.state::<Arc<Engine>>().apply(UiAction::StopSession {});
            }
            "quit" => close(app.clone()),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                open(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{countdown, notice_room, shortened};

    #[test]
    fn the_session_makes_room_for_short_and_long_notices() {
        assert_eq!([0, 30, 42, 43, 88].map(notice_room), [47.0, 47.0, 47.0, 66.0, 85.0]);
    }

    #[test]
    fn the_time_is_short_and_never_negative() {
        for (left, text) in
            [(1_500_000, "25:00"), (1_499_001, "25:00"), (59_000, "00:59"), (-5, "00:00"), (3_661_000, "1:01:01")]
        {
            assert_eq!(countdown(left), text);
        }
    }

    #[test]
    fn long_tasks_are_shortened() {
        assert_eq!(shortened("Essay", 10), "Essay");
        assert_eq!(shortened("Essay about volcanoes", 10), "Essay abo…");
        assert_eq!(shortened("éééé", 3), "éé…");
    }
}

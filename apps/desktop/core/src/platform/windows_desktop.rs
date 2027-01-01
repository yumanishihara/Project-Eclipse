//! The foreground window on Windows 11.
//!
//! Windows reports a change of the foreground window as an event. Only the program name, the
//! title (if the caller asks for it) and the minimized state are used. The name that people know
//! comes from the version information of the program file, as in Task Manager. Nothing is injected
//! into other programs, and windows of programs with administrator rights are not affected.

use crate::activity::{Desktop, Foreground};
use async_trait::async_trait;
use std::path::Path;
use std::sync::{Mutex, Once};
use tokio::sync::Notify;
use windows::core::{BOOL, HSTRING, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST};
use windows::Win32::Storage::FileSystem::{GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetForegroundWindow, GetMessageW, GetWindow, GetWindowRect, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, ShowWindowAsync, EVENT_SYSTEM_FOREGROUND, GW_OWNER, MSG, SW_MINIMIZE,
    WINEVENT_OUTOFCONTEXT,
};

static CHANGED: Notify = Notify::const_new();
static LISTEN: Once = Once::new();

/// Store applications live in a window of this program.
const FRAME_HOST: &str = "applicationframehost.exe";

/// The file of the program in front and what it calls itself, so that it is read only once.
static NAMED: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

pub struct WindowsDesktop;

impl WindowsDesktop {
    pub fn new() -> Self {
        LISTEN.call_once(|| {
            // Events arrive in the message loop of the thread that asked for them. Without them
            // the caller still looks every second.
            let _ = std::thread::Builder::new().name("foreground".into()).spawn(listen);
        });
        Self
    }
}

fn listen() {
    // SAFETY: the callback is a function without state, and this thread runs a message loop
    // until the process ends.
    unsafe {
        let event = EVENT_SYSTEM_FOREGROUND;
        let hook = SetWinEventHook(event, event, None, Some(on_event), 0, 0, WINEVENT_OUTOFCONTEXT);
        if hook.is_invalid() {
            return;
        }
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {}
    }
}

unsafe extern "system" fn on_event(_: HWINEVENTHOOK, _: u32, _: HWND, _: i32, _: i32, _: u32, _: u32) {
    CHANGED.notify_one();
}

fn handle(window: isize) -> HWND {
    HWND(window as *mut _)
}

fn process_of(window: HWND) -> u32 {
    let mut process = 0;
    // SAFETY: `process` outlives the call. A window that no longer exists yields 0.
    unsafe { GetWindowThreadProcessId(window, Some(&mut process)) };
    process
}

/// Whether the window in front fills its whole screen. The desktop and the taskbar do so too.
pub(super) fn fullscreen() -> bool {
    let mut area = RECT::default();
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: the structures outlive the calls. A window that is gone leads to an error.
    unsafe {
        let window = GetForegroundWindow();
        if window.is_invalid() || GetWindowRect(window, &mut area).is_err() {
            return false;
        }
        let monitor = MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST);
        if !GetMonitorInfoW(monitor, &mut info).as_bool() || area != info.rcMonitor {
            return false;
        }
        let file = program_file(process_of(window)).and_then(|path| file_name(&path)).unwrap_or_default();
        !file.eq_ignore_ascii_case("explorer.exe")
    }
}

/// The place of a program.
fn program_file(process: u32) -> Option<String> {
    if process == 0 {
        return None;
    }
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    // SAFETY: the handle is closed after its only use, and `length` is the size of the buffer.
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buffer.as_mut_ptr()), &mut length);
        let _ = CloseHandle(handle);
        result.ok()?;
    }
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

/// The file name of a program, without its folder.
fn file_name(path: &str) -> Option<String> {
    Some(Path::new(path).file_name()?.to_string_lossy().into_owned())
}

/// The description in the version information of a program file, such as "Visual Studio Code"
/// for `Code.exe`.
pub(super) fn description(path: &str) -> Option<String> {
    let file = HSTRING::from(path);
    // SAFETY: every pointer that `VerQueryValueW` returns points into `data`, which outlives its
    // use, and the lengths come from the same call.
    unsafe {
        let size = GetFileVersionInfoSizeW(&file, None);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        GetFileVersionInfoW(&file, None, size, data.as_mut_ptr().cast()).ok()?;
        let query = |name: &str| {
            let (mut value, mut length) = (std::ptr::null_mut(), 0u32);
            let found = VerQueryValueW(data.as_ptr().cast(), &HSTRING::from(name), &mut value, &mut length).as_bool();
            (found && !value.is_null() && length > 0).then_some((value, length as usize))
        };
        let (languages, bytes) = query(r"\VarFileInfo\Translation")?;
        let languages = std::slice::from_raw_parts(languages.cast::<[u8; 4]>(), bytes / 4);
        languages.iter().find_map(|&[a, b, c, d]| {
            let (language, page) = (u16::from_le_bytes([a, b]), u16::from_le_bytes([c, d]));
            let (text, length) = query(&format!(r"\StringFileInfo\{language:04x}{page:04x}\FileDescription"))?;
            let text = std::slice::from_raw_parts(text.cast::<[u8; 2]>(), length);
            let text: Vec<u16> =
                text.iter().map(|unit| u16::from_le_bytes(*unit)).take_while(|unit| *unit != 0).collect();
            Some(String::from_utf16_lossy(&text).trim().to_string()).filter(|text| !text.is_empty())
        })
    }
}

fn name_of(path: &str) -> Option<String> {
    let mut named = NAMED.lock().unwrap_or_else(|error| error.into_inner());
    match &*named {
        Some((known, name)) if known == path => name.clone(),
        _ => {
            let name = description(path);
            *named = Some((path.into(), name.clone()));
            name
        }
    }
}

/// The program behind the frame of a Store application.
fn hosted_process(frame: HWND) -> Option<u32> {
    struct Search {
        frame: u32,
        found: Option<u32>,
    }
    unsafe extern "system" fn visit(child: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the reference passed below, which outlives the enumeration.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        let process = process_of(child);
        if process != 0 && process != search.frame {
            search.found = Some(process);
        }
        BOOL::from(search.found.is_none())
    }
    let mut search = Search { frame: process_of(frame), found: None };
    // SAFETY: the callback runs only during this call.
    unsafe {
        let _ = EnumChildWindows(Some(frame), Some(visit), LPARAM(&mut search as *mut Search as isize));
    }
    search.found
}

/// The place of the program that owns a window, and its process.
fn program_of(window: HWND) -> Option<(String, u32)> {
    let process = process_of(window);
    let path = program_file(process)?;
    if file_name(&path)?.eq_ignore_ascii_case(FRAME_HOST) {
        if let Some(hosted) = hosted_process(window) {
            if let Some(path) = program_file(hosted) {
                return Some((path, hosted));
            }
        }
    }
    Some((path, process))
}

/// The visible main windows of one process.
fn windows_of(process: u32) -> Vec<HWND> {
    struct Search {
        process: u32,
        found: Vec<HWND>,
    }
    unsafe extern "system" fn visit(window: HWND, search: LPARAM) -> BOOL {
        // SAFETY: `search` is the reference passed below, which outlives the enumeration.
        let search = unsafe { &mut *(search.0 as *mut Search) };
        // SAFETY: only reads the state of a window, which may already be gone.
        let main = unsafe { IsWindowVisible(window).as_bool() && GetWindow(window, GW_OWNER).is_err() };
        if main && process_of(window) == search.process {
            search.found.push(window);
        }
        true.into()
    }
    let mut search = Search { process, found: Vec::new() };
    // SAFETY: the callback runs only during this call.
    unsafe {
        let _ = EnumWindows(Some(visit), LPARAM(&mut search as *mut Search as isize));
    }
    search.found
}

#[async_trait]
impl Desktop for WindowsDesktop {
    async fn changed(&self) {
        CHANGED.notified().await;
    }

    fn foreground(&self) -> Option<Foreground> {
        // SAFETY: no arguments. The result can be null while the focus moves.
        let window = unsafe { GetForegroundWindow() };
        if window.is_invalid() {
            return None;
        }
        let (path, process) = program_of(window)?;
        Some(Foreground {
            program: file_name(&path)?,
            bundle: None,
            system: false,
            name: name_of(&path),
            window: window.0 as isize,
            process,
        })
    }

    fn title(&self, window: isize) -> Option<String> {
        let mut buffer = [0u16; 512];
        // SAFETY: for windows of other processes Windows returns a stored copy, so a program
        // that does not respond cannot block Eclipse.
        let length = unsafe { GetWindowTextW(handle(window), &mut buffer) };
        (length > 0).then(|| String::from_utf16_lossy(&buffer[..length as usize]))
    }

    fn minimize(&self, window: isize) {
        // SAFETY: only posts a request to the window and does not wait for it.
        unsafe {
            let _ = ShowWindowAsync(handle(window), SW_MINIMIZE);
        }
    }

    fn minimize_all(&self, window: isize) {
        self.minimize(window);
        for other in windows_of(process_of(handle(window))) {
            self.minimize(other.0 as isize);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// With a program that every Windows has, and one without version information.
    #[test]
    fn a_program_is_known_by_the_name_it_gives_itself() {
        let shell = format!(r"{}\explorer.exe", std::env::var("WINDIR").unwrap());
        let name = name_of(&shell);
        println!("explorer.exe is {name:?}");
        assert!(name.as_ref().is_some_and(|name| name.len() > 3 && !name.contains('\0')), "{name:?}");
        assert_eq!(name_of(&shell), name, "remembered");
        let own = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        assert_eq!((name_of(&own), name_of(r"C:\missing.exe")), (None, None));
    }
    use std::sync::mpsc;
    use std::time::{Duration, Instant};
    use windows::core::w;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, IsIconic, IsWindow, PeekMessageW, PM_REMOVE, WINDOW_EX_STYLE,
        WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    /// With a real window of this process. Whether Windows gives it the focus depends on the
    /// computer, so that part is a manual test.
    #[test]
    fn a_window_is_named_read_and_minimized_but_not_closed() {
        let _screen = crate::platform::SCREEN.lock().unwrap_or_else(|error| error.into_inner());
        let (sender, receiver) = mpsc::channel();
        let (stop, stopped) = mpsc::channel::<()>();
        let window = std::thread::spawn(move || unsafe {
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0),
                w!("STATIC"),
                w!("Synthetic window"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                0,
                0,
                300,
                200,
                None,
                None,
                None,
                None,
            )
            .unwrap();
            sender.send(window.0 as isize).unwrap();
            while stopped.try_recv().is_err() {
                let mut message = MSG::default();
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        let id = receiver.recv().unwrap();
        let desktop = WindowsDesktop::new();
        assert_eq!(desktop.title(id).as_deref(), Some("Synthetic window"));
        let own = std::env::current_exe().unwrap().file_name().unwrap().to_string_lossy().into_owned();
        let found = program_of(handle(id)).map(|(path, process)| (file_name(&path).unwrap(), process));
        assert_eq!(found, Some((own, std::process::id())));
        assert!(windows_of(std::process::id()).contains(&handle(id)));
        desktop.minimize_all(id);
        let limit = Instant::now() + Duration::from_secs(5);
        while !unsafe { IsIconic(handle(id)) }.as_bool() {
            assert!(Instant::now() < limit, "the window was not minimized");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(unsafe { IsWindow(Some(handle(id))) }.as_bool(), "it still exists");
        println!("foreground: {:?}", desktop.foreground().map(|found| found.program));
        stop.send(()).unwrap();
        window.join().unwrap();
        // The window is gone now.
        desktop.minimize(id);
        assert_eq!(program_of(handle(id)), None);
    }
}

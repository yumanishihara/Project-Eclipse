//! The foreground window on Windows 11.
//!
//! Windows reports a change of the foreground window as an event. Only the program name, the
//! title (if the caller asks for it) and the minimized state are used. Nothing is injected
//! into other programs, and windows of programs with administrator rights are not affected.

use crate::activity::{Desktop, Foreground};
use async_trait::async_trait;
use std::path::Path;
use std::sync::Once;
use tokio::sync::Notify;
use windows::core::{BOOL, PWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetForegroundWindow, GetMessageW, GetWindow, GetWindowTextW,
    GetWindowThreadProcessId, IsWindowVisible, ShowWindowAsync, EVENT_SYSTEM_FOREGROUND, GW_OWNER, MSG, SW_MINIMIZE,
    WINEVENT_OUTOFCONTEXT,
};

static CHANGED: Notify = Notify::const_new();
static LISTEN: Once = Once::new();

/// Store applications live in a window of this program.
const FRAME_HOST: &str = "applicationframehost.exe";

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

/// The file name of a program, without its folder.
fn program_name(process: u32) -> Option<String> {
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
    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    Some(Path::new(&path).file_name()?.to_string_lossy().into_owned())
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

fn program_of(window: HWND) -> Option<(String, u32)> {
    let process = process_of(window);
    let program = program_name(process)?;
    if program.eq_ignore_ascii_case(FRAME_HOST) {
        if let Some(hosted) = hosted_process(window) {
            if let Some(program) = program_name(hosted) {
                return Some((program, hosted));
            }
        }
    }
    Some((program, process))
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
        let (program, process) = program_of(window)?;
        Some(Foreground { program, window: window.0 as isize, process })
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
        assert_eq!(program_of(handle(id)), Some((own, std::process::id())));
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

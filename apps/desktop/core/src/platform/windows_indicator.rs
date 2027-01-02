//! The small label next to an application that Eclipse checks, on Windows 11.
//!
//! It looks like the other windows of Eclipse. The window can never become the foreground window: it
//! does not take the focus, lets every click through to the application below, and has no entry
//! in the taskbar or in Alt+Tab. So it cannot disturb the application or cause another check.

use crate::engine::Indicator;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreateRoundRectRgn, CreateSolidBrush, DeleteObject, DrawTextW, EndPaint, FillRect,
    FrameRgn, GetDC, GetMonitorInfoW, InvalidateRect, MonitorFromWindow, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, SetWindowRgn, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DRAW_TEXT_FORMAT, DT_CALCRECT,
    DT_NOPREFIX, DT_WORDBREAK, FF_DONTCARE, FW_NORMAL, HDC, HFONT, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    OUT_DEFAULT_PRECIS, PAINTSTRUCT, TRANSPARENT,
};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, PostMessageW, RegisterClassW,
    SetLayeredWindowAttributes, SetWindowPos, SetWindowTextW, ShowWindow, HWND_TOPMOST, LWA_ALPHA, MA_NOACTIVATE, MSG,
    SWP_NOACTIVATE, SWP_SHOWWINDOW, SW_HIDE, WM_APP, WM_MOUSEACTIVATE, WM_PAINT, WNDCLASSW, WS_EX_LAYERED,
    WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};

const CHANGED: u32 = WM_APP + 1;
/// Background, text and border: `--panel`, `--text` and `--line` of `ui/src/style.css`. All are
/// shades of grey, so the byte order of Windows makes no difference.
const LIGHT: [COLORREF; 3] = [COLORREF(0x00ff_ffff), COLORREF(0x0017_1717), COLORREF(0x00d9_d9d9)];
const DARK: [COLORREF; 3] = [COLORREF(0x001b_1b1b), COLORREF(0x00f5_f5f5), COLORREF(0x003a_3a3a)];
static IS_DARK: AtomicBool = AtomicBool::new(false);

fn colors() -> [COLORREF; 3] {
    if IS_DARK.load(Ordering::Relaxed) {
        DARK
    } else {
        LIGHT
    }
}

/// White or black, like the other windows of Eclipse.
pub fn set_dark(dark: bool) {
    if IS_DARK.swap(dark, Ordering::Relaxed) != dark {
        let shown = WANTED.lock().unwrap_or_else(|error| error.into_inner()).clone();
        show_indicator(shown.as_ref());
    }
}

const FORMAT: DRAW_TEXT_FORMAT = DRAW_TEXT_FORMAT(DT_WORDBREAK.0 | DT_NOPREFIX.0);
/// At 100 percent scaling.
const MARGIN: i32 = 16;
const PADDING: (i32, i32) = (14, 10);
const TEXT_WIDTH: i32 = 320;
/// The width and height of the ellipse, so twice the radius of the other boxes.
const CORNER: i32 = 24;

struct Shown {
    text: String,
    dpi: i32,
}

static WANTED: Mutex<Option<Indicator>> = Mutex::new(None);
static SHOWN: Mutex<Shown> = Mutex::new(Shown { text: String::new(), dpi: 96 });
static WINDOW: OnceLock<Option<isize>> = OnceLock::new();

/// Shows the label, changes it or removes it. Returns at once.
pub fn show_indicator(indicator: Option<&Indicator>) {
    if indicator.is_none() && WINDOW.get().is_none() {
        return; // The window is created when it is needed for the first time.
    }
    *WANTED.lock().unwrap_or_else(|error| error.into_inner()) = indicator.cloned();
    if let Some(window) = window() {
        // SAFETY: only posts a message to a window of this process.
        unsafe {
            let _ = PostMessageW(Some(window), CHANGED, WPARAM(0), LPARAM(0));
        }
    }
}

fn window() -> Option<HWND> {
    let window = WINDOW.get_or_init(|| {
        let (sender, receiver) = std::sync::mpsc::channel();
        let run = move || {
            let window = create();
            let _ = sender.send(window.map(|window| window.0 as isize));
            let mut message = MSG::default();
            // SAFETY: the usual loop of the thread that owns the window.
            while window.is_some() && unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
                unsafe { DispatchMessageW(&message) };
            }
        };
        std::thread::Builder::new().name("indicator".into()).spawn(run).ok()?;
        receiver.recv().ok()?
    });
    window.map(|window| HWND(window as *mut _))
}

fn create() -> Option<HWND> {
    let name = w!("EclipseIndicator");
    let class = WNDCLASSW { lpfnWndProc: Some(handle_message), lpszClassName: name, ..Default::default() };
    let style = WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_TRANSPARENT | WS_EX_LAYERED;
    // SAFETY: the class name is static, and the callback keeps no references.
    unsafe {
        if RegisterClassW(&class) == 0 {
            return None;
        }
        let window = CreateWindowExW(style, name, PCWSTR::null(), WS_POPUP, 0, 0, 1, 1, None, None, None, None).ok()?;
        SetLayeredWindowAttributes(window, COLORREF(0), 240, LWA_ALPHA).ok()?;
        Some(window)
    }
}

unsafe extern "system" fn handle_message(window: HWND, message: u32, first: WPARAM, second: LPARAM) -> LRESULT {
    match message {
        CHANGED => {
            let wanted = WANTED.lock().unwrap_or_else(|error| error.into_inner()).clone();
            update(window, wanted);
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => {
            paint(window);
            LRESULT(0)
        }
        // SAFETY: passes on what Windows sent.
        _ => unsafe { DefWindowProcW(window, message, first, second) },
    }
}

fn scaled(value: i32, dpi: i32) -> i32 {
    value * dpi / 96
}

/// Draws or, with `DT_CALCRECT`, only measures the text. Every object is released again.
fn draw(context: HDC, shown: &Shown, area: &mut RECT, format: DRAW_TEXT_FORMAT) {
    let mut text: Vec<u16> = shown.text.encode_utf16().collect();
    if text.is_empty() {
        // Windows can ask for the first picture before there is a text, and `DrawTextW` reads the
        // first character even if the length is 0.
        return;
    }
    // SAFETY: the device context belongs to the caller, and the old font is selected again
    // before the new one is deleted.
    unsafe {
        let font: HFONT = CreateFontW(
            -scaled(14, shown.dpi),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            CLEARTYPE_QUALITY,
            FF_DONTCARE.0.into(),
            w!("Segoe UI"),
        );
        let old = SelectObject(context, font.into());
        SetBkMode(context, TRANSPARENT);
        SetTextColor(context, colors()[1]);
        DrawTextW(context, &mut text, area, format);
        SelectObject(context, old);
        let _ = DeleteObject(font.into());
    }
}

fn update(window: HWND, wanted: Option<Indicator>) {
    let Some(wanted) = wanted else {
        // SAFETY: the window belongs to this thread, as everywhere below.
        unsafe {
            let _ = ShowWindow(window, SW_HIDE);
        }
        return;
    };
    // SAFETY: the structures outlive the calls. A window that is gone leads to the main screen.
    unsafe {
        let monitor = MonitorFromWindow(HWND(wanted.window as *mut _), MONITOR_DEFAULTTOPRIMARY);
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(monitor, &mut info);
        let (mut dpi, mut vertical) = (96, 96);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi, &mut vertical);
        let shown = Shown { text: wanted.text, dpi: dpi as i32 };
        let size = |value| scaled(value, shown.dpi);

        let mut area = RECT { right: size(TEXT_WIDTH), ..Default::default() };
        let context = GetDC(Some(window));
        draw(context, &shown, &mut area, FORMAT | DT_CALCRECT);
        ReleaseDC(Some(window), context);
        let (width, height) = (area.right + 2 * size(PADDING.0), area.bottom + 2 * size(PADDING.1));
        let left = info.rcWork.right - width - size(MARGIN);
        let top = info.rcWork.bottom - height - size(MARGIN);

        // For screen readers.
        let _ = SetWindowTextW(window, &HSTRING::from(&shown.text));
        *SHOWN.lock().unwrap_or_else(|error| error.into_inner()) = shown;
        // Windows owns the region afterwards.
        let corner = scaled(CORNER, dpi as i32);
        SetWindowRgn(window, Some(CreateRoundRectRgn(0, 0, width + 1, height + 1, corner, corner)), false);
        let flags = SWP_NOACTIVATE | SWP_SHOWWINDOW;
        let _ = SetWindowPos(window, Some(HWND_TOPMOST), left, top, width, height, flags);
        let _ = InvalidateRect(Some(window), None, true);
    }
}

fn paint(window: HWND) {
    let shown = SHOWN.lock().unwrap_or_else(|error| error.into_inner());
    // SAFETY: begin and end belong together, and brushes and the region are deleted after their only use.
    unsafe {
        let mut paint = PAINTSTRUCT::default();
        let context = BeginPaint(window, &mut paint);
        let mut whole = RECT::default();
        let _ = windows::Win32::UI::WindowsAndMessaging::GetClientRect(window, &mut whole);
        let [background, _, line] = colors();
        let brush = CreateSolidBrush(background);
        FillRect(context, &whole, brush);
        let _ = DeleteObject(brush.into());
        let corner = scaled(CORNER, shown.dpi);
        let edge = CreateRoundRectRgn(0, 0, whole.right + 1, whole.bottom + 1, corner, corner);
        let brush = CreateSolidBrush(line);
        let _ = FrameRgn(context, edge, brush, scaled(1, shown.dpi), scaled(1, shown.dpi));
        let _ = DeleteObject(brush.into());
        let _ = DeleteObject(edge.into());
        let (horizontal, vertical) = (scaled(PADDING.0, shown.dpi), scaled(PADDING.1, shown.dpi));
        let mut area =
            RECT { left: horizontal, top: vertical, right: whole.right - horizontal, bottom: whole.bottom - vertical };
        draw(context, &shown, &mut area, FORMAT);
        let _ = EndPaint(window, &paint);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::POINT;
    use windows::Win32::Graphics::Gdi::{GetPixel, UpdateWindow};
    use windows::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextW, IsWindowVisible, WindowFromPoint,
        GWL_EXSTYLE, SW_SHOWNOACTIVATE,
    };

    fn wait(what: &str, done: impl Fn() -> bool) {
        let limit = Instant::now() + Duration::from_secs(5);
        while !done() {
            assert!(Instant::now() < limit, "{what}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// With the real window. How it looks over other programs is a manual test.
    #[test]
    fn the_label_appears_and_ends_without_taking_the_focus_or_clicks() {
        let _screen = crate::platform::SCREEN.lock().unwrap_or_else(|error| error.into_inner());
        show_indicator(None);
        assert!(WINDOW.get().is_none(), "nothing is created without a check");
        // The first picture may be requested before the first text.
        let early = window().unwrap();
        let mut drawn = false;
        for _ in 0..3 {
            let _ = unsafe { ShowWindow(early, SW_SHOWNOACTIVATE) };
            drawn |= unsafe { InvalidateRect(Some(early), None, true).as_bool() && UpdateWindow(early).as_bool() };
        }
        assert!(drawn);
        let before = unsafe { GetForegroundWindow() };
        let label = |text: &str| Indicator { text: text.into(), checking: true, window: 0 };
        let text = "Checking Steam…";
        show_indicator(Some(&label(text)));
        let window = window().unwrap();
        let visible = || unsafe { IsWindowVisible(window) }.as_bool();
        let title = || {
            let mut buffer = [0u16; 200];
            let length = unsafe { GetWindowTextW(window, &mut buffer) };
            String::from_utf16_lossy(&buffer[..length as usize])
        };
        let place = || {
            let mut place = RECT::default();
            unsafe { GetWindowRect(window, &mut place) }.unwrap();
            place
        };
        let height = || place().bottom - place().top;
        wait("it appears", || visible() && title() == text && height() > 20);
        let (place, first) = (place(), height());
        assert!(place.right - place.left > 100, "{place:?}");

        let style = unsafe { GetWindowLongPtrW(window, GWL_EXSTYLE) } as u32;
        let needed = WS_EX_NOACTIVATE | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW;
        assert_eq!(style & needed.0, needed.0);
        let middle = POINT { x: (place.left + place.right) / 2, y: (place.top + place.bottom) / 2 };
        assert_ne!(unsafe { WindowFromPoint(middle) }, window, "clicks reach what is below");

        // A longer reason makes it larger, and nothing changes the foreground window.
        let reason = "Steam was not checked. AI is not available because of an error. Open Eclipse to try again.";
        show_indicator(Some(&label(reason)));
        wait("it changes", || title() == reason && height() > first);
        assert_eq!(unsafe { GetForegroundWindow() }, before);
        let color = unsafe {
            let context = GetDC(Some(window));
            let color = GetPixel(context, 12, 5);
            ReleaseDC(Some(window), context);
            color
        };
        println!("color of the label: {:06x} (expected {:06x})", color.0, colors()[0].0);

        show_indicator(None);
        wait("it ends", || !visible());
        assert_eq!(unsafe { GetForegroundWindow() }, before);
    }
}

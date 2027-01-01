//! The application in the foreground on macOS.
//!
//! Its name and hiding it need no permission. The title of its window, and minimizing only that
//! window, need the permission "Accessibility", which only the user can give in System Settings.
//! It is used for nothing else: no other elements are read, and no input is seen or sent.
//!
//! macOS tells which application is in front through the main run loop, and so it does with
//! changes. The desktop application runs one; a program without it would always see the same
//! application.

use crate::activity::{Desktop, Foreground};
use async_trait::async_trait;
use objc2::rc::{autoreleasepool, Retained};
use objc2::runtime::NSObject;
use objc2::{define_class, msg_send, sel, ClassType};
use objc2_app_kit::{NSRunningApplication, NSWorkspace, NSWorkspaceDidActivateApplicationNotification};
use objc2_core_foundation::{
    kCFBooleanFalse, kCFBooleanTrue, CFArray, CFBoolean, CFDictionary, CFRetained, CFString, CFType,
};
use objc2_foundation::{NSActivityOptions, NSNotification, NSProcessInfo, NSString};
use std::ptr::{null_mut, NonNull};
use std::sync::Once;
use tokio::sync::Notify;

type Error = i32;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrustedWithOptions(options: Option<&CFDictionary>) -> u8;
    fn AXUIElementCreateSystemWide() -> *mut CFType;
    fn AXUIElementCreateApplication(process: libc::pid_t) -> *mut CFType;
    fn AXUIElementSetMessagingTimeout(element: &CFType, seconds: f32) -> Error;
    fn AXUIElementCopyAttributeValue(element: &CFType, name: &CFString, value: *mut *mut CFType) -> Error;
    fn AXUIElementSetAttributeValue(element: &CFType, name: &CFString, value: &CFType) -> Error;
}

/// An application that does not respond may delay Eclipse only this long.
const PATIENCE_SECONDS: f32 = 0.25;
/// More windows than this are not looked at.
const MAX_WINDOWS: usize = 30;
/// Everything below this folder is a part of macOS itself: Finder, Dock, sign-in and security
/// dialogs, VoiceOver, input methods. The applications that come with macOS are elsewhere.
const SYSTEM_FOLDER: &str = "/System/Library/";

static CHANGED: Notify = Notify::const_new();

pub struct MacDesktop;

/// Whether the user gave the permission "Accessibility". With `ask`, macOS shows its own
/// question once, which leads to System Settings.
pub fn accessibility(ask: bool) -> bool {
    // SAFETY: the constant is a string that exists as long as the process, and the dictionary
    // has the documented key and type.
    unsafe {
        let options = ask.then(|| {
            let yes: &CFBoolean = kCFBooleanTrue.expect("exists on every system");
            CFDictionary::from_slices(&[kAXTrustedCheckOptionPrompt], &[yes])
        });
        AXIsProcessTrustedWithOptions(options.as_ref().map(|options| options.as_opaque())) != 0
    }
}

/// Takes over a reference that the caller has to release.
fn owned(value: *mut CFType) -> Option<CFRetained<CFType>> {
    // SAFETY: only used for results of functions with "Create" or "Copy" in their name.
    NonNull::new(value).map(|value| unsafe { CFRetained::from_raw(value) })
}

fn attribute(element: &CFType, name: &'static str) -> Option<CFRetained<CFType>> {
    let mut value = null_mut();
    // SAFETY: `value` outlives the call and is only used if it succeeded.
    let result = unsafe { AXUIElementCopyAttributeValue(element, &CFString::from_static_str(name), &mut value) };
    (result == 0).then(|| owned(value)).flatten()
}

/// The element that stands for an application, if the user gave the permission.
fn element(process: isize) -> Option<CFRetained<CFType>> {
    static PATIENCE: Once = Once::new();
    if !accessibility(false) {
        return None;
    }
    PATIENCE.call_once(|| {
        // SAFETY: no arguments. Set on this element, the limit applies to every request of Eclipse.
        if let Some(system) = owned(unsafe { AXUIElementCreateSystemWide() }) {
            // SAFETY: the element is valid.
            unsafe { AXUIElementSetMessagingTimeout(&system, PATIENCE_SECONDS) };
        }
    });
    // SAFETY: accepts every number. An application that no longer exists only yields errors.
    owned(unsafe { AXUIElementCreateApplication(process as libc::pid_t) })
}

fn window_in_use(application: &CFType) -> Option<CFRetained<CFType>> {
    attribute(application, "AXFocusedWindow").or_else(|| attribute(application, "AXMainWindow"))
}

fn is_set(element: &CFType, name: &'static str) -> bool {
    attribute(element, name).is_some_and(|value| value.downcast_ref::<CFBoolean>().is_some_and(CFBoolean::as_bool))
}

fn set(element: &CFType, name: &'static str, value: bool) -> bool {
    // SAFETY: the constants exist on every system, and the attributes used here are booleans.
    unsafe {
        let value = if value { kCFBooleanTrue } else { kCFBooleanFalse }.expect("exists on every system");
        AXUIElementSetAttributeValue(element, &CFString::from_static_str(name), value) == 0
    }
}

/// Whether the application shows another window than this one. Only their state is read. Without
/// an answer, it is not hidden for now: a window of it may be one that the user needs.
fn shows_others(application: &CFType, window: &CFType) -> bool {
    let Some(windows) = attribute(application, "AXWindows") else { return true };
    let Some(windows) = windows.downcast_ref::<CFArray>() else { return true };
    // SAFETY: the documented content of this attribute is a list of elements.
    let windows = unsafe { windows.cast_unchecked::<CFType>() };
    windows.iter().take(MAX_WINDOWS).any(|other| *other != *window && !is_set(&other, "AXMinimized"))
}

define_class!(
    /// Hears from macOS that another application is in front.
    // SAFETY: NSObject has no requirements for subclasses, and this one has no state.
    #[unsafe(super(NSObject))]
    #[name = "EclipseActivationObserver"]
    struct Observer;

    impl Observer {
        #[unsafe(method(activated:))]
        fn activated(&self, _: &NSNotification) {
            CHANGED.notify_one();
        }
    }
);

impl MacDesktop {
    pub fn new() -> Self {
        static LISTEN: Once = Once::new();
        LISTEN.call_once(|| {
            // SAFETY: `new` of NSObject. The method exists above and accepts a notification. The
            // center does not keep the observer alive, so it is kept until the process ends.
            unsafe {
                let observer: Retained<Observer> = msg_send![Observer::class(), new];
                NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(
                    &observer,
                    sel!(activated:),
                    Some(NSWorkspaceDidActivateApplicationNotification),
                    None,
                );
                std::mem::forget(observer);
            }
        });
        Self
    }
}

/// macOS slows the timers of applications without a visible window down ("App Nap"). Sessions,
/// limits and the connection to the browser need them. The computer may still sleep.
pub fn stay_responsive() {
    let reason = NSString::from_str("Focus sessions and limits run without a window");
    let options = NSActivityOptions::UserInitiatedAllowingIdleSystemSleep;
    // Ends with the process.
    std::mem::forget(NSProcessInfo::processInfo().beginActivityWithOptions_reason(options, &reason));
}

fn application(process: isize) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(process as libc::pid_t)
}

/// The name of the bundle, such as "Safari.app". Unlike the shown name, it is the same in
/// every language.
fn program_of(application: &NSRunningApplication) -> Option<String> {
    let place = application.bundleURL().or_else(|| application.executableURL())?;
    Some(place.lastPathComponent()?.to_string())
}

fn is_system(application: &NSRunningApplication) -> bool {
    let place = application.bundleURL().or_else(|| application.executableURL()).and_then(|place| place.path());
    place.is_some_and(|place| place.to_string().starts_with(SYSTEM_FOLDER))
}

/// `window` is the number of the process, because macOS hides applications, not windows.
#[async_trait]
impl Desktop for MacDesktop {
    async fn changed(&self) {
        CHANGED.notified().await
    }

    fn foreground(&self) -> Option<Foreground> {
        autoreleasepool(|_| {
            let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            let process = front.processIdentifier();
            (process > 0)
                .then(|| {
                    Some(Foreground {
                        program: program_of(&front)?,
                        name: front.localizedName().map(|name| name.to_string()),
                        bundle: front.bundleIdentifier().map(|bundle| bundle.to_string()),
                        system: is_system(&front),
                        window: process as isize,
                        process: process as u32,
                    })
                })
                .flatten()
        })
    }

    fn title_access(&self) -> bool {
        accessibility(false)
    }

    fn title(&self, window: isize) -> Option<String> {
        autoreleasepool(|_| {
            let title = attribute(&*window_in_use(&*element(window)?)?, "AXTitle")?;
            Some(title.downcast_ref::<CFString>()?.to_string()).filter(|title| !title.is_empty())
        })
    }

    fn minimize(&self, window: isize) {
        let done = autoreleasepool(|_| {
            let Some(application) = element(window) else { return false };
            let Some(found) = window_in_use(&application) else { return false };
            // A window in full screen can neither be minimized nor hidden well. It leaves full
            // screen first, which takes a moment, and is minimized when Eclipse looks again.
            if is_set(&found, "AXFullScreen") {
                return set(&found, "AXFullScreen", false);
            }
            // Without another window the application would stay in front with nothing to show,
            // and its time would still count. So it is hidden too.
            // Asked before, because an application may not answer while its window moves.
            let others = shows_others(&application, &found);
            set(&found, "AXMinimized", true) && others
        });
        // Also without the permission, or for a window that cannot be minimized.
        if !done {
            hide(window);
        }
    }

    fn minimize_all(&self, window: isize) {
        let leaves_full_screen = autoreleasepool(|_| {
            let found = element(window).and_then(|application| window_in_use(&application));
            found.is_some_and(|found| is_set(&found, "AXFullScreen") && set(&found, "AXFullScreen", false))
        });
        if !leaves_full_screen {
            hide(window);
        }
    }
}

/// Like Command-H. The user brings it back with a click in the Dock.
fn hide(process: isize) {
    autoreleasepool(|_| application(process).map(|application| application.hide()));
}

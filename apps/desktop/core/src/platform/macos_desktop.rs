//! The application in the foreground on macOS.
//!
//! Its name and hiding it need no permission. The title of its window, and minimizing only that
//! window, need the permission "Accessibility", which only the user can give in System Settings.
//! It is used for nothing else: no other elements are read, and no input is seen or sent.
//!
//! macOS tells the name of the front application through the main run loop. The desktop
//! application runs one; a program without it would always see the same application.

use crate::activity::{Desktop, Foreground};
use async_trait::async_trait;
use objc2::rc::{autoreleasepool, Retained};
use objc2_app_kit::{NSRunningApplication, NSWorkspace};
use objc2_core_foundation::{kCFBooleanTrue, CFBoolean, CFDictionary, CFRetained, CFString, CFType};
use std::ptr::{null_mut, NonNull};

type Error = i32;

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    static kAXTrustedCheckOptionPrompt: &'static CFString;
    fn AXIsProcessTrustedWithOptions(options: Option<&CFDictionary>) -> u8;
    fn AXUIElementCreateApplication(process: libc::pid_t) -> *mut CFType;
    fn AXUIElementSetMessagingTimeout(element: &CFType, seconds: f32) -> Error;
    fn AXUIElementCopyAttributeValue(element: &CFType, name: &CFString, value: *mut *mut CFType) -> Error;
    fn AXUIElementSetAttributeValue(element: &CFType, name: &CFString, value: &CFType) -> Error;
}

/// An application that does not respond may delay Eclipse only this long.
const PATIENCE_SECONDS: f32 = 0.25;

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

fn window_in_use(process: isize) -> Option<CFRetained<CFType>> {
    if !accessibility(false) {
        return None;
    }
    // SAFETY: accepts every number. An application that no longer exists only yields errors.
    let application = owned(unsafe { AXUIElementCreateApplication(process as libc::pid_t) })?;
    // SAFETY: the element is valid.
    unsafe { AXUIElementSetMessagingTimeout(&application, PATIENCE_SECONDS) };
    let window = attribute(&application, "AXFocusedWindow")?;
    // SAFETY: as above. The limit belongs to each element.
    unsafe { AXUIElementSetMessagingTimeout(&window, PATIENCE_SECONDS) };
    Some(window)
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

/// `window` is the number of the process, because macOS hides applications, not windows.
#[async_trait]
impl Desktop for MacDesktop {
    async fn changed(&self) {
        // The caller looks every second.
        std::future::pending().await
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
            let title = attribute(&*window_in_use(window)?, "AXTitle")?;
            Some(title.downcast_ref::<CFString>()?.to_string()).filter(|title| !title.is_empty())
        })
    }

    fn minimize(&self, window: isize) {
        let minimized = autoreleasepool(|_| {
            let Some(found) = window_in_use(window) else { return false };
            // SAFETY: the constant exists on every system, and the attribute is a boolean.
            let result = unsafe {
                let yes: &CFBoolean = kCFBooleanTrue.expect("exists on every system");
                AXUIElementSetAttributeValue(&found, &CFString::from_static_str("AXMinimized"), yes)
            };
            result == 0
        });
        // Without the permission, or for a window that cannot be minimized.
        if !minimized {
            self.minimize_all(window);
        }
    }

    fn minimize_all(&self, window: isize) {
        // Like Command-H. The user brings it back with a click in the Dock.
        autoreleasepool(|_| application(window).map(|application| application.hide()));
    }
}

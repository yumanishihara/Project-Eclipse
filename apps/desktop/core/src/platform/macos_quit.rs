//! The question of macOS whether an application may be quit.
//!
//! "Quit" in the Dock and scripts end an application through it, without the menu of Eclipse. So do
//! signing out, restarting and shutting down, which are never refused. Force Quit and Activity
//! Monitor do not ask at all.

use objc2::ffi::class_addMethod;
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Imp, NSObject, Sel};
use objc2::{msg_send, sel, MainThreadMarker};
use objc2_app_kit::{NSApplication, NSRunningApplication};
use objc2_foundation::{NSAppleEventDescriptor, NSAppleEventManager};
use std::sync::OnceLock;

/// `kAEQuitReason`: only there if the whole session of the user ends.
const REASON: u32 = u32::from_be_bytes(*b"why?");
/// `keySenderPIDAttr`
const SENDER: u32 = u32::from_be_bytes(*b"spid");

static ALLOWED: OnceLock<Box<dyn Fn() -> bool + Send + Sync>> = OnceLock::new();

/// Whether macOS itself wants to end every application.
fn system_ends() -> bool {
    let Some(event) = NSAppleEventManager::sharedAppleEventManager().currentAppleEvent() else { return false };
    let attribute = |key: u32| -> Option<Retained<NSAppleEventDescriptor>> {
        // SAFETY: a method of this class with this signature. The key is a `FourCharCode`.
        unsafe { msg_send![&event, attributeDescriptorForKeyword: key] }
    };
    // SAFETY: as above.
    let parameter: Option<Retained<NSAppleEventDescriptor>> =
        unsafe { msg_send![&event, paramDescriptorForKeyword: REASON] };
    if parameter.is_some() || attribute(REASON).is_some() {
        return true;
    }
    let sender = attribute(SENDER).map(|sender| sender.int32Value());
    sender
        .and_then(NSRunningApplication::runningApplicationWithProcessIdentifier)
        .and_then(|sender| sender.bundleIdentifier())
        .is_some_and(|name| name.to_string() == "com.apple.loginwindow")
}

/// `applicationShouldTerminate:` with `NSTerminateCancel` or `NSTerminateNow`.
extern "C-unwind" fn should_terminate(_: &NSObject, _: Sel, _: *mut AnyObject) -> usize {
    usize::from(system_ends() || ALLOWED.get().is_none_or(|allowed| allowed()))
}

/// From now on, macOS quits Eclipse only if `allowed` says so, except when the user signs out,
/// restarts or shuts down. Returns whether that worked. Only for the main thread.
pub fn ask_before_quitting(allowed: impl Fn() -> bool + Send + Sync + 'static) -> bool {
    let Some(main) = MainThreadMarker::new() else { return false };
    let Some(delegate) = NSApplication::sharedApplication(main).delegate() else { return false };
    if ALLOWED.set(Box::new(allowed)).is_err() {
        return false;
    }
    let class: *const AnyClass = AsRef::<AnyObject>::as_ref(&*delegate).class();
    // SAFETY: the delegate of the window library has no such method, otherwise nothing is added.
    // The function has the signature that the types describe: an unsigned number from an object, a
    // selector and an object.
    unsafe {
        let function: extern "C-unwind" fn(&NSObject, Sel, *mut AnyObject) -> usize = should_terminate;
        let function: Imp = std::mem::transmute(function);
        class_addMethod(class.cast_mut(), sel!(applicationShouldTerminate:), function, c"Q@:@".as_ptr()).as_bool()
    }
}

//! A real application in the foreground of macOS. Runs without the usual test program, because
//! macOS reports changes only to a program whose main thread runs a run loop.

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    use eclipse_core::activity::normalize_app;
    use objc2_core_foundation::{kCFRunLoopDefaultMode, CFRunLoop};
    use std::process::Command;
    use std::time::{Duration, Instant};

    let wait = |label: &str, check: &dyn Fn() -> bool| {
        let end = Instant::now() + Duration::from_secs(30);
        while !check() {
            assert!(Instant::now() < end, "timed out: {label}");
            // SAFETY: the constant exists on every system.
            CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, 0.1, false);
        }
    };
    let desktop = eclipse_core::platform::desktop().expect("supported");
    let front = || desktop.foreground().and_then(|found| Some((normalize_app(&found.program).ok()?, found)));
    println!("at first: {:?}", desktop.foreground());

    let opened = Command::new("open").args(["-F", "-a", "Calculator"]).status().expect("open exists");
    assert!(opened.success());
    wait("Calculator is in the foreground", &|| front().is_some_and(|(name, _)| name == "calculator"));
    let (_, found) = front().unwrap();
    println!("permission for titles: {}, title: {:?}", desktop.title_access(), desktop.title(found.window));

    desktop.minimize_all(found.window);
    wait("it is no longer in the foreground", &|| front().is_none_or(|(name, _)| name != "calculator"));
    let runs = || Command::new("kill").args(["-0", &found.process.to_string()]).status().unwrap().success();
    assert!(runs(), "it still runs");

    assert!(Command::new("open").args(["-a", "Calculator"]).status().unwrap().success());
    wait("the user can bring it back", &|| front().is_some_and(|(name, _)| name == "calculator"));
    desktop.minimize(found.window);
    wait("one window works too", &|| front().is_none_or(|(name, _)| name != "calculator") || desktop.title_access());
    assert!(runs(), "it still runs");
    Command::new("kill").arg(found.process.to_string()).status().unwrap();
    println!("an application was named, hidden and brought back");
}

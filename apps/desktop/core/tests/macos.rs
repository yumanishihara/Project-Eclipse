//! Real applications in the foreground of macOS, and the reaction of a session to them. Runs
//! without the usual test program, because macOS reports changes only to a program whose main
//! thread runs a run loop.
//!
//! It takes the screen for about a minute and uses Calculator and TextEdit. What a computer does
//! not allow is reported as "NOT TESTED".

#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() {
    mac::test();
}

#[cfg(target_os = "macos")]
mod mac {
    use eclipse_core::activity::{Desktop, Foreground};
    use eclipse_core::inference::manager::InferenceManager;
    use eclipse_core::inference::mock::{MockFactory, MockMonitor};
    use eclipse_core::ui::{SiteList, UiAction};
    use eclipse_core::Engine;
    use objc2_core_foundation::{kCFRunLoopDefaultMode, CFRunLoop};
    use serde_json::json;
    use std::process::Command;
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    fn run_loop(seconds: f64) {
        // SAFETY: the constant exists on every system.
        CFRunLoop::run_in_mode(unsafe { kCFRunLoopDefaultMode }, seconds, false);
    }

    fn reached(seconds: u64, check: &dyn Fn() -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs(seconds);
        while !check() {
            if Instant::now() > end {
                return false;
            }
            run_loop(0.02);
        }
        true
    }

    fn wait(label: &str, check: &dyn Fn() -> bool) {
        assert!(reached(30, check), "timed out: {label}");
    }

    fn open(arguments: &[&str]) {
        assert!(Command::new("open").args(arguments).status().expect("open exists").success());
    }

    fn runs(process: u32) -> bool {
        Command::new("kill").args(["-0", &process.to_string()]).status().unwrap().success()
    }

    /// Asks the system about the windows of an application, independently of Eclipse.
    fn ask(script: &str) -> Option<String> {
        let script = format!("tell application \"System Events\" to tell process \"TextEdit\" to {script}");
        let output = Command::new("osascript").args(["-e", &script]).output().unwrap();
        if !output.status.success() {
            println!("{script}: {}", String::from_utf8_lossy(&output.stderr).trim());
        }
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).trim().to_string())
    }

    pub fn test() {
        let desktop = eclipse_core::platform::desktop().expect("supported");
        println!("at first: {:?}", desktop.foreground());
        println!("permission for titles: {}", desktop.title_access());
        one_application(&*desktop);
        windows(&*desktop);
        session(desktop);
    }

    fn front(desktop: &dyn Desktop) -> Option<(String, Foreground)> {
        desktop.foreground().and_then(|found| Some((found.app()?, found)))
    }

    fn one_application(desktop: &dyn Desktop) {
        let is_front = || front(desktop).is_some_and(|(name, _)| name == "calculator");
        open(&["-F", "-a", "Calculator"]);
        wait("Calculator is in the foreground", &is_front);
        let (_, found) = front(desktop).unwrap();
        println!("{found:?}, title: {:?}", desktop.title(found.window));
        assert_eq!(found.bundle.as_deref(), Some("com.apple.calculator"));
        assert!(!found.system);

        desktop.minimize_all(found.window);
        wait("it is no longer in the foreground", &|| !is_front());
        assert!(runs(found.process), "it still runs");

        open(&["-a", "Calculator"]);
        wait("the user can bring it back", &is_front);
        desktop.minimize(found.window);
        wait("without another window, it leaves the foreground", &|| !is_front());
        assert!(runs(found.process), "it still runs");
        Command::new("kill").arg(found.process.to_string()).status().unwrap();

        open(&["-a", "Finder"]);
        wait("Finder is in the foreground", &|| front(desktop).is_some_and(|(name, _)| name == "finder"));
        assert!(front(desktop).unwrap().1.system, "a part of macOS is recognized");
        println!("TESTED: an application was named, hidden and brought back.");
    }

    /// Two windows of one application, and one in full screen. Nothing in them may be lost.
    fn windows(desktop: &dyn Desktop) {
        let is_front = || front(desktop).is_some_and(|(name, _)| name == "textedit");
        let directory = tempfile::tempdir().unwrap();
        let files = ["first", "second"].map(|name| directory.path().join(format!("{name}.txt")));
        for file in &files {
            std::fs::write(file, "synthetic").unwrap();
            open(&["-a", "TextEdit", &file.to_string_lossy()]);
            wait("TextEdit is in the foreground", &is_front);
            run_loop(1.5);
        }
        let (_, found) = front(desktop).unwrap();
        let count = || ask("count windows");
        if !desktop.title_access() || count().as_deref() != Some("2") {
            println!("NOT TESTED: windows one by one, because this computer does not allow it.");
        } else {
            assert!(desktop.title(found.window).is_some_and(|title| title.contains("second")));
            let minimized = || ask("count (windows whose value of attribute \"AXMinimized\" is true)");
            desktop.minimize(found.window);
            wait("one window is minimized", &|| minimized().as_deref() == Some("1"));
            run_loop(1.0);
            assert!(is_front(), "the other window of the application stays");
            println!("TESTED: one of two windows was minimized.");

            let full = || ask("value of attribute \"AXFullScreen\" of window 1").as_deref() == Some("true");
            ask("set value of attribute \"AXFullScreen\" of window 1 to true");
            if reached(10, &full) {
                run_loop(2.0);
                let end = Instant::now() + Duration::from_secs(30);
                // Like a session, which looks again and again.
                while is_front() {
                    assert!(Instant::now() < end, "the application in full screen stays in front");
                    desktop.minimize(found.window);
                    run_loop(2.0);
                }
                assert!(!full());
                println!("TESTED: a window left full screen and was minimized.");
            } else {
                println!("NOT TESTED: full screen.");
            }
            assert_eq!(count().as_deref(), Some("2"), "no window was closed");
        }
        assert!(runs(found.process), "it still runs");
        Command::new("kill").arg(found.process.to_string()).status().unwrap();
    }

    /// The whole way from a blocked application in front to the end of the session.
    fn session(desktop: Arc<dyn Desktop>) {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let directory = tempfile::tempdir().unwrap();
        let manager = InferenceManager::new(Arc::new(MockFactory::default()), Arc::new(MockMonitor::default()));
        let engine = Engine::open(directory.path(), Arc::new(manager)).unwrap();
        let act = |action| engine.apply(action).unwrap();
        act(UiAction::FinishOnboarding { consent: false });
        act(UiAction::AddTask { title: "Study biology".into() });
        act(UiAction::AddSite { list: SiteList::BlockedApps, pattern: "Calculator.app".into(), always: false });
        runtime.spawn(engine.clone().run());
        runtime.spawn(engine.clone().monitor(desktop.clone()));
        let is_front = || front(&*desktop).is_some_and(|(name, _)| name == "calculator");
        let stays = |label: &str| {
            open(&["-a", "Calculator"]);
            wait("Calculator is in the foreground", &is_front);
            assert!(!reached(4, &|| !is_front()), "{label}");
        };

        act(UiAction::StartSession { minutes: 30 });
        stays("without the permission of the user nothing happens");
        act(UiAction::UpdateSettings { patch: json!({ "applicationMonitoring": true }) });
        wait("the blocked application leaves the foreground", &|| !is_front());
        for round in 1..=2 {
            // Longer than the pause in which Eclipse does not react twice.
            run_loop(6.0);
            open(&["-a", "Calculator"]);
            let opened = Instant::now();
            reached(5, &is_front);
            wait("it leaves the foreground again", &|| !is_front());
            println!("round {round}: away after {:?}", opened.elapsed());
        }
        let restriction = engine.snapshot().restriction.expect("the user sees why");
        println!("{}", restriction.message);
        act(UiAction::StopSession {});
        assert!(engine.snapshot().restriction.is_none());
        stays("after the session nothing is restricted");
        let (_, found) = front(&*desktop).unwrap();
        assert!(runs(found.process));
        Command::new("kill").arg(found.process.to_string()).status().unwrap();
        runtime.block_on(engine.close());
        println!("TESTED: a session kept a blocked application away until it ended.");
    }
}

//! Applications in the foreground: what they are called, which of them are never touched,
//! and how often a restriction may act on them.
//!
//! Nothing here depends on an operating system. [`Desktop`] is what a platform has to
//! provide, and `engine/desktop.rs` makes the decisions.

use crate::util::clean_text;
use async_trait::async_trait;
use std::collections::HashMap;
use std::time::{Duration, Instant};

/// A window in the foreground. `window` only has a meaning for the platform.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Foreground {
    /// The file name of the program.
    pub program: String,
    /// What the program calls itself, such as "Visual Studio Code" for `Code.exe`.
    pub name: Option<String>,
    pub window: isize,
    /// The number of its process.
    pub process: u32,
}

/// Access to the foreground window. Nothing else is observed: no other windows, no input,
/// no window content and no images.
#[async_trait]
pub trait Desktop: Send + Sync {
    /// Returns when another window may be in the foreground. It may also never return; the
    /// caller looks regularly anyway.
    async fn changed(&self);
    fn foreground(&self) -> Option<Foreground>;
    /// Called only if the user allowed it, during a session, for ordinary applications.
    fn title(&self, window: isize) -> Option<String>;
    /// Whether the system lets Eclipse read titles. On macOS the user has to allow it there.
    fn title_access(&self) -> bool {
        true
    }
    /// Minimizes the window. Must not close it, wait for it or change anything else.
    fn minimize(&self, window: isize);
    /// The same for all windows of its process. Nothing is learned about the others.
    fn minimize_all(&self, window: isize) {
        self.minimize(window);
    }
}

pub const MAX_APP_CHARS: usize = 100;

/// Turns `C:\Games\Example.EXE` or `Example.exe` into `example`.
pub fn normalize_app(raw: &str) -> Result<String, String> {
    let name = raw.trim().trim_matches('"').rsplit(['/', '\\']).next().unwrap_or_default().to_lowercase();
    let name = name.strip_suffix(".exe").or_else(|| name.strip_suffix(".app")).unwrap_or(&name).trim().to_string();
    let valid = name.chars().any(char::is_alphanumeric)
        && name.chars().count() <= MAX_APP_CHARS
        && !name.chars().any(|c| c.is_control() || matches!(c, '*' | '?' | '<' | '>' | '|' | ':' | '"'));
    if valid {
        Ok(name)
    } else {
        Err(format!("\"{}\" is not the name of a program. Example: discord.exe", clean_text(raw, 60)))
    }
}

/// How people know the program. File names such as `Code.exe` say little, also to the model.
pub fn app_name(app: &str, own: Option<&str>) -> String {
    let own = own.map(|name| clean_text(name, MAX_APP_CHARS)).filter(|name| name.chars().any(char::is_alphanumeric));
    own.unwrap_or_else(|| display_name(app))
}

fn display_name(app: &str) -> String {
    let mut chars = app.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

/// Parts of the system, accessibility tools, security and recovery. They stay usable in
/// every situation and are never evaluated. Eclipse itself belongs here too.
const ESSENTIAL: &[&str] = &[
    // Eclipse
    "project-eclipse",
    "eclipse-desktop",
    "eclipse-native-host",
    "msedgewebview2",
    // Desktop, task bar, start menu, search, settings and system dialogs
    "explorer",
    "applicationframehost",
    "startmenuexperiencehost",
    "shellexperiencehost",
    "shellhost",
    "searchhost",
    "searchapp",
    "searchui",
    "textinputhost",
    "systemsettings",
    "control",
    "rundll32",
    "dwm",
    "sihost",
    "pickerhost",
    "openwith",
    "credentialuibroker",
    "consent",
    "lockapp",
    "logonui",
    "winlogon",
    "csrss",
    "taskmgr",
    "mmc",
    "msiexec",
    "uninstall",
    "un_a", // The copy that an uninstaller starts.
    "au_",
    "werfault",
    "securityhealthhost",
    "sechealthui",
    "quickassist",
    "rstrui",
    "phoneexperiencehost",
    // Accessibility
    "narrator",
    "magnify",
    "osk",
    "tabtip",
    "voiceaccess",
    "livecaptions",
    "nvda",
    "nvda_uiaccess",
    "nvda_nouiaccess",
    "jfw",
    "fusion",
    "zoomtext",
    "natspeak",
    // The same on macOS
    "project eclipse",
    "systemuiserver",
    "windowmanager",
    "control center",
    "controlcenter",
    "notification center",
    "notificationcenter",
    "system preferences",
    "securityagent",
    "coreautha",
    "coreservicesuiagent",
    "universalaccessauthwarn",
    "usernotificationcenter",
    "screensaverengine",
    "installer",
    "migration assistant",
    "disk utility",
    "voiceover utility",
    "assistivecontrol",
    "accessibility reader",
    "finder",
    "dock",
    "loginwindow",
    "system settings",
    "activity monitor",
    "voiceover",
    "spotlight",
];

/// Never evaluated, and their window titles are never read. Still subject to explicit rules.
const PRIVATE: &[&str] = &[
    "1password",
    "bitwarden",
    "keepass",
    "keepassxc",
    "lastpass",
    "dashlane",
    "protonpass",
    "keeper",
    "nordpass",
    "enpass",
    "authy desktop",
    "outlook",
    "microsoft outlook",
    "mail",
    "olk",
    "thunderbird",
    "hxoutlook",
    "proton mail",
    "protonmail bridge",
    "signal",
    "keychain access",
    "passwords",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppKind {
    Essential,
    Private,
    Browser,
    Ordinary,
}

pub fn app_kind(app: &str) -> AppKind {
    let listed = |list: &[&str]| list.iter().any(|name| name.eq_ignore_ascii_case(app));
    if listed(ESSENTIAL) {
        AppKind::Essential
    } else if listed(PRIVATE) {
        AppKind::Private
    } else if crate::browsers::by_program(app).is_some() {
        // The extension evaluates pages; the application around them is not evaluated again.
        AppKind::Browser
    } else {
        AppKind::Ordinary
    }
}

/// A title without counters and markers, so that "(3) Chat" and "(4) Chat ●" are the same, and
/// a spinner such as "⠋ build" is not a new title several times a second.
pub fn stable_title(raw: &str) -> String {
    let kept: String = raw
        .chars()
        .map(|c| {
            let moves = matches!(c, '\u{2190}'..='\u{2bff}' | '·' | '•');
            if moves || c.is_ascii_digit() || matches!(c, '(' | ')' | '[' | ']' | '*' | '%' | ':') {
                ' '
            } else {
                c
            }
        })
        .collect();
    clean_text(&kept, 200)
}

/// Limits how often a window is minimized and a notice is shown, so that Eclipse never
/// fights with a program or the user.
#[derive(Default)]
pub struct Cooldown {
    apps: HashMap<String, Acted>,
}

struct Acted {
    first: Instant,
    last: Instant,
    count: u32,
    notified: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reaction {
    /// Also tell the user why, in the window of Eclipse.
    pub notify: bool,
}

impl Cooldown {
    const PAUSE: Duration = Duration::from_secs(3);
    const LONG_PAUSE: Duration = Duration::from_secs(30);
    const NOTICE_PAUSE: Duration = Duration::from_secs(60);
    /// A program that returns this often within one period is left alone for longer.
    const LIMIT: u32 = 3;
    const PERIOD: Duration = Duration::from_secs(120);

    pub fn act(&mut self, app: &str, now: Instant) -> Option<Reaction> {
        let since = |time: Instant| now.saturating_duration_since(time);
        self.apps.retain(|_, acted| since(acted.last) < Self::PERIOD);
        let Some(acted) = self.apps.get_mut(app) else {
            self.apps.insert(app.into(), Acted { first: now, last: now, count: 1, notified: now });
            return Some(Reaction { notify: true });
        };
        let pause = if acted.count >= Self::LIMIT { Self::LONG_PAUSE } else { Self::PAUSE };
        if since(acted.last) < pause {
            return None;
        }
        if since(acted.first) >= Self::PERIOD {
            (acted.first, acted.count) = (now, 0);
        }
        acted.last = now;
        acted.count += 1;
        let notify = since(acted.notified) >= Self::NOTICE_PAUSE;
        if notify {
            acted.notified = now;
        }
        Some(Reaction { notify })
    }

    pub fn clear(&mut self) {
        self.apps.clear();
    }
}

/// A simulated desktop for tests and development.
#[cfg(any(test, feature = "mock-provider"))]
#[derive(Default)]
pub struct MockDesktop {
    pub current: std::sync::Mutex<Option<(String, Option<String>)>>,
    /// What the program in front calls itself.
    pub name: std::sync::Mutex<Option<String>>,
    pub titles_read: std::sync::Mutex<Vec<String>>,
    pub minimized: std::sync::Mutex<Vec<String>>,
    pub process: std::sync::atomic::AtomicU32,
}

#[cfg(any(test, feature = "mock-provider"))]
impl MockDesktop {
    pub fn show(&self, program: &str, title: &str) {
        *self.current.lock().unwrap() = Some((program.into(), Some(title.into())));
    }
    pub fn minimized(&self) -> usize {
        self.minimized.lock().unwrap().len()
    }
}

#[cfg(any(test, feature = "mock-provider"))]
#[async_trait]
impl Desktop for MockDesktop {
    async fn changed(&self) {
        std::future::pending().await
    }
    fn foreground(&self) -> Option<Foreground> {
        self.current.lock().unwrap().as_ref().map(|(program, _)| Foreground {
            program: program.clone(),
            name: self.name.lock().unwrap().clone(),
            window: 1,
            process: self.process.load(std::sync::atomic::Ordering::Relaxed),
        })
    }
    fn title(&self, _: isize) -> Option<String> {
        let current = self.current.lock().unwrap().clone()?;
        self.titles_read.lock().unwrap().push(current.0);
        current.1
    }
    fn minimize(&self, _: isize) {
        if let Some((program, _)) = self.current.lock().unwrap().take() {
            self.minimized.lock().unwrap().push(program);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn program_names_are_normalized() {
        for (raw, name) in [
            ("Discord.exe", "discord"),
            (r#""C:\Program Files\Some Game\Game.EXE""#, "game"),
            ("/Applications/Steam.app", "steam"),
            ("  notepad++ ", "notepad++"),
            ("Übung.exe", "übung"),
        ] {
            assert_eq!(normalize_app(raw).as_deref(), Ok(name));
        }
        for raw in ["", " ", ".exe", "a*b", "...", &"x".repeat(101)] {
            assert!(normalize_app(raw).is_err(), "{raw}");
        }
        assert_eq!(app_name("discord", None), "Discord");
        assert_eq!(app_name("code", Some(" Visual Studio\nCode ")), "Visual Studio Code");
        assert_eq!(app_name("code", Some(" - ")), "Code", "an empty name is no name");
    }

    #[test]
    fn the_system_accessibility_and_eclipse_are_never_touched() {
        for app in [
            "explorer",
            "taskmgr",
            "narrator",
            "nvda",
            "systemsettings",
            "lockapp",
            "consent",
            "project-eclipse",
            "project eclipse",
            "system settings",
        ] {
            assert_eq!(app_kind(app), AppKind::Essential, "{app}");
        }
        assert_eq!(app_kind("keepassxc"), AppKind::Private);
        assert_eq!(app_kind("chrome"), AppKind::Browser);
        for app in ["discord", "steam", "code", "explorer2"] {
            assert_eq!(app_kind(app), AppKind::Ordinary, "{app}");
        }
    }

    #[test]
    fn counters_in_titles_do_not_matter() {
        assert_eq!(stable_title("(3) General ● Chat"), stable_title("(12) General Chat"));
        assert_ne!(stable_title("Physics notes"), stable_title("Movie night"));
        for spinner in ["⠋ build", "⠙ build", "✳ build", "◐ build", "build •"] {
            assert_eq!(stable_title(spinner), "build", "{spinner}");
        }
        assert_eq!(stable_title("Übung – 微積分"), "Übung – 微積分");
    }

    #[test]
    fn a_returning_window_is_not_fought() {
        let mut cooldown = Cooldown::default();
        let start = Instant::now();
        let mut acts = Vec::new();
        let mut notices = 0;
        // The program comes back at once, every time.
        for tenth in 0..1200 {
            if let Some(reaction) = cooldown.act("game", start + Duration::from_millis(tenth * 100)) {
                acts.push(tenth / 10);
                notices += u32::from(reaction.notify);
            }
        }
        assert_eq!(&acts[..4], [0, 3, 6, 36]);
        assert!(acts.len() <= 6 && notices <= 2, "{acts:?} {notices}");
        // Another program has its own limit.
        assert_eq!(cooldown.act("other", start), Some(Reaction { notify: true }));
    }
}

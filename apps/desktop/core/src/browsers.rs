//! The browsers Eclipse knows: how their programs are called, where they look for the
//! messaging host, and how their extensions are set up.
//!
//! One table for all of them, so that a new browser needs an entry and no new logic. What the
//! extension itself has to do differently is in `apps/chrome-extension/browser.js`.

use crate::activity::normalize_app;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    /// Loads the extension as it is.
    Chromium,
    /// Needs its own manifest and identifies extensions in another way.
    Firefox,
    /// Known, but without an extension of Eclipse.
    None,
}

#[derive(Debug)]
pub struct Browser {
    pub id: &'static str,
    pub name: &'static str,
    pub family: Family,
    /// What the browser calls its private windows.
    pub private_name: &'static str,
    /// The page where extensions are managed. It can only be opened by the user.
    pub extensions_page: &'static str,
    /// Normalized names of its programs on every system.
    pub programs: &'static [&'static str],
    /// Below `HKEY_CURRENT_USER\Software`.
    pub registry: &'static [&'static str],
    /// Below `~/Library/Application Support`.
    pub mac_folders: &'static [&'static str],
    /// Below the home folder.
    pub linux_folders: &'static [&'static str],
}

const CHROME_REGISTRY: &str = r"Google\Chrome";
const CHROME_MAC: &str = "Google/Chrome";

pub const BROWSERS: &[Browser] = &[
    Browser {
        id: "chrome",
        name: "Google Chrome",
        family: Family::Chromium,
        private_name: "Incognito",
        extensions_page: "chrome://extensions",
        programs: &["chrome", "google chrome", "google-chrome", "google-chrome-stable", "google chrome for testing"],
        registry: &[CHROME_REGISTRY],
        mac_folders: &[CHROME_MAC],
        linux_folders: &[".config/google-chrome"],
    },
    Browser {
        id: "edge",
        name: "Microsoft Edge",
        family: Family::Chromium,
        private_name: "InPrivate",
        extensions_page: "edge://extensions",
        programs: &["msedge", "microsoft edge", "microsoft-edge", "microsoft-edge-stable"],
        registry: &[r"Microsoft\Edge"],
        mac_folders: &["Microsoft Edge"],
        linux_folders: &[".config/microsoft-edge"],
    },
    Browser {
        id: "brave",
        name: "Brave",
        family: Family::Chromium,
        private_name: "Private",
        extensions_page: "brave://extensions",
        programs: &["brave", "brave browser", "brave-browser"],
        // Versions differ in whether they look for the key of Chrome too.
        registry: &[r"BraveSoftware\Brave-Browser", CHROME_REGISTRY],
        mac_folders: &["BraveSoftware/Brave-Browser"],
        linux_folders: &[".config/BraveSoftware/Brave-Browser"],
    },
    Browser {
        id: "opera",
        name: "Opera",
        family: Family::Chromium,
        private_name: "Private",
        extensions_page: "opera://extensions",
        programs: &["opera", "opera_gx", "opera gx"],
        registry: &[CHROME_REGISTRY],
        mac_folders: &["com.operasoftware.Opera", "com.operasoftware.OperaGX", CHROME_MAC],
        linux_folders: &[".config/opera", ".config/google-chrome"],
    },
    Browser {
        id: "vivaldi",
        name: "Vivaldi",
        family: Family::Chromium,
        private_name: "Private",
        extensions_page: "vivaldi://extensions",
        programs: &["vivaldi", "vivaldi-stable", "vivaldi-bin"],
        registry: &["Vivaldi", CHROME_REGISTRY],
        mac_folders: &["Vivaldi"],
        linux_folders: &[".config/vivaldi"],
    },
    Browser {
        id: "chromium",
        name: "Chromium",
        family: Family::Chromium,
        private_name: "Incognito",
        extensions_page: "chrome://extensions",
        programs: &["chromium", "chromium-browser"],
        registry: &["Chromium"],
        mac_folders: &["Chromium"],
        linux_folders: &[".config/chromium"],
    },
    Browser {
        id: "firefox",
        name: "Firefox",
        family: Family::Firefox,
        private_name: "Private",
        extensions_page: "about:debugging#/runtime/this-firefox",
        programs: &["firefox", "firefox-bin", "firefox developer edition", "firefox nightly"],
        registry: &["Mozilla"],
        mac_folders: &["Mozilla"],
        linux_folders: &[".mozilla"],
    },
    // An extension for Safari has to be part of a signed macOS application, see
    // docs/architecture/desktop.md.
    Browser {
        id: "safari",
        name: "Safari",
        family: Family::None,
        private_name: "Private",
        extensions_page: "",
        programs: &["safari", "safari technology preview"],
        registry: &[],
        mac_folders: &[],
        linux_folders: &[],
    },
    Browser {
        id: "arc",
        name: "Arc",
        family: Family::None,
        private_name: "Incognito",
        extensions_page: "",
        programs: &["arc"],
        registry: &[],
        mac_folders: &[],
        linux_folders: &[],
    },
    Browser {
        id: "iexplore",
        name: "Internet Explorer",
        family: Family::None,
        private_name: "InPrivate",
        extensions_page: "",
        programs: &["iexplore"],
        registry: &[],
        mac_folders: &[],
        linux_folders: &[],
    },
];

impl Browser {
    pub fn supported(&self) -> bool {
        self.family != Family::None
    }
}

pub fn by_id(id: &str) -> Option<&'static Browser> {
    BROWSERS.iter().find(|browser| browser.id == id)
}

/// `program` is a file name or path as the system reports it.
pub fn by_program(program: &str) -> Option<&'static Browser> {
    let name = normalize_app(program).ok()?;
    BROWSERS.iter().find(|browser| browser.programs.contains(&name.as_str()))
}

/// The browser that started this process. The host uses it, because a browser does not say
/// which one it is. Between them there can be a shell.
pub fn of_this_process() -> Option<&'static Browser> {
    crate::platform::ancestors().iter().find_map(|program| by_program(program))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn programs_belong_to_one_browser() {
        let all: Vec<_> = BROWSERS.iter().flat_map(|browser| browser.programs).collect();
        assert_eq!(all.len(), all.iter().collect::<HashSet<_>>().len());
        for program in all {
            assert_eq!(normalize_app(program).as_deref(), Ok(*program), "already normalized");
        }
        for (program, id) in [
            (r"C:\Program Files\Google\Chrome\Application\chrome.exe", "chrome"),
            ("msedge.exe", "edge"),
            ("brave.exe", "brave"),
            ("opera.exe", "opera"),
            ("vivaldi.exe", "vivaldi"),
            ("firefox.exe", "firefox"),
            ("/Applications/Safari.app", "safari"),
            ("Brave Browser", "brave"),
        ] {
            assert_eq!(by_program(program).map(|browser| browser.id), Some(id));
        }
        assert!(by_program("notepad.exe").is_none());
        // The embedded browser of other programs, among them Eclipse, is not Edge.
        assert!(by_program("msedgewebview2.exe").is_none());
    }

    #[test]
    fn every_supported_browser_can_find_the_host() {
        for browser in BROWSERS.iter().filter(|browser| browser.supported()) {
            assert!(
                !browser.registry.is_empty() && !browser.mac_folders.is_empty() && !browser.linux_folders.is_empty()
            );
            assert!(!browser.extensions_page.is_empty());
        }
    }
}

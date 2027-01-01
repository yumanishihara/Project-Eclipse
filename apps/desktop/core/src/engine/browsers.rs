//! Which browsers are connected, and what happens to one that is not.
//!
//! During a session, a browser without its extension would be a way around every rule for
//! websites. Eclipse then minimizes it, as it does with other programs, but only if it is
//! really in use, after a period of grace, and never while it cannot tell which browser a
//! connection belongs to. The user can always set the extension up, allow the browser as an
//! application, or end the session.

use super::*;
use crate::browsers::{self, Browser, BROWSERS};
use crate::ui::{BrowserState, BrowserStatus};
use std::time::Instant;

/// Starting a browser, an update of the extension and a restart of its worker take a moment.
pub const GRACE: Duration = Duration::from_secs(20);
/// The extension reports every 15 seconds. After this time without a word it does not work.
pub const SILENCE: Duration = Duration::from_secs(50);
/// How long a browser stays usable to install or repair its extension.
pub const SETUP: Duration = Duration::from_secs(5 * 60);

struct Connection {
    browser: Option<&'static Browser>,
    heard: Instant,
    private_access: Option<bool>,
}

#[derive(Default)]
pub(super) struct Browsers {
    connections: HashMap<String, Connection>,
    installed: Vec<&'static str>,
    /// In the foreground without a connection: the process, and since when. A new process is
    /// a new start of the browser.
    missing: HashMap<&'static str, (u32, Instant)>,
    setup: HashMap<&'static str, Instant>,
    /// For the user interface, to notice changes that happen only because time passes.
    shown: Vec<(&'static str, BrowserState)>,
}

impl Browsers {
    pub fn count(&self) -> usize {
        self.connections.len()
    }

    /// Whether every connected browser that told it allows the extension in private windows.
    pub fn private_access(&self) -> Option<bool> {
        self.connections.values().filter_map(|connection| connection.private_access).reduce(|all, one| all && one)
    }

    fn state(&self, browser: &Browser, now: Instant) -> BrowserState {
        let own =
            || self.connections.values().filter(|connection| connection.browser.is_some_and(|b| b.id == browser.id));
        if !browser.supported() {
            BrowserState::Unsupported
        } else if own().any(|connection| now.saturating_duration_since(connection.heard) < SILENCE) {
            BrowserState::Connected
        } else if own().next().is_some() {
            BrowserState::Silent
        } else {
            BrowserState::Disconnected
        }
    }

    /// Whether some connection could belong to any browser.
    fn uncertain(&self) -> bool {
        self.connections.values().any(|connection| connection.browser.is_none())
    }

    /// Notes that a browser is in use. Afterwards `lacks_extension` can tell how long already.
    pub fn observe(&mut self, app: &str, process: u32, now: Instant) {
        let Some(browser) = browsers::by_program(app) else { return };
        if matches!(self.state(browser, now), BrowserState::Connected | BrowserState::Unsupported) || self.uncertain() {
            self.missing.remove(browser.id);
        } else if self.missing.get(browser.id).is_none_or(|(known, _)| *known != process) {
            self.missing.insert(browser.id, (process, now));
        }
    }

    fn setup_left(&self, id: &str, now: Instant) -> Option<Duration> {
        self.setup.get(id).map(|end| end.saturating_duration_since(now)).filter(|left| !left.is_zero())
    }

    pub fn lacks_extension(&self, app: &str, now: Instant) -> Option<&'static Browser> {
        let browser = browsers::by_program(app)?;
        let (_, since) = self.missing.get(browser.id)?;
        (now.saturating_duration_since(*since) >= GRACE && self.setup_left(browser.id, now).is_none())
            .then_some(browser)
    }

    pub fn statuses(&self, now: Instant) -> Vec<BrowserStatus> {
        let status = |browser: &'static Browser| {
            let state = self.state(browser, now);
            if !self.installed.contains(&browser.id) && state != BrowserState::Connected {
                return None;
            }
            let own =
                self.connections.values().filter(|connection| connection.browser.is_some_and(|b| b.id == browser.id));
            Some(BrowserStatus {
                id: browser.id,
                name: browser.name,
                firefox: browser.family == browsers::Family::Firefox,
                private_name: browser.private_name,
                extensions_page: browser.extensions_page,
                state,
                private_access: own.filter_map(|connection| connection.private_access).reduce(|all, one| all && one),
                setup_seconds: self.setup_left(browser.id, now).map(|left| left.as_secs()),
            })
        };
        BROWSERS.iter().filter_map(status).collect()
    }

    /// Returns whether a browser stopped or began to answer since the last call.
    pub fn time_passed(&mut self, now: Instant) -> bool {
        self.setup.retain(|_, end| *end > now);
        let states = BROWSERS.iter().map(|browser| (browser.id, self.state(browser, now))).collect();
        std::mem::replace(&mut self.shown, states) != self.shown
    }
}

impl Engine {
    /// `browser` is the one that started the messaging host, if that is known.
    pub fn browser_connected(&self, prefix: &str, browser: Option<&str>) {
        let mut inner = self.lock();
        let browser = browser.and_then(browsers::by_id);
        let connection = Connection { browser, heard: Instant::now(), private_access: None };
        inner.browsers.connections.insert(prefix.into(), connection);
        self.browser_answers(&mut inner);
        self.changes.send_modify(|count| *count += 1);
    }

    pub fn browser_disconnected(&self, prefix: &str) {
        let mut inner = self.lock();
        inner.browsers.connections.remove(prefix);
        inner.reports.remove(prefix);
        inner.incognito.retain(|context, _| !context.starts_with(prefix));
        self.changes.send_modify(|count| *count += 1);
    }

    /// Any request shows that the extension works.
    pub fn browser_heard(&self, prefix: &str) {
        let mut inner = self.lock();
        let now = Instant::now();
        let Some(connection) = inner.browsers.connections.get_mut(prefix) else { return };
        let silent = now.saturating_duration_since(connection.heard) >= SILENCE;
        connection.heard = now;
        if silent {
            self.browser_answers(&mut inner);
            self.changes.send_modify(|count| *count += 1);
        }
    }

    /// The restriction of a browser that works again is over.
    fn browser_answers(&self, inner: &mut Inner) {
        let now = Instant::now();
        let back = |browser: &&Browser| inner.browsers.state(browser, now) == BrowserState::Connected;
        let back: Vec<&'static Browser> = BROWSERS.iter().filter(back).collect();
        for browser in back {
            inner.browsers.missing.remove(browser.id);
            inner.browsers.setup.remove(browser.id);
            if inner.restriction.as_ref().is_some_and(|last| last.browser == Some(browser.id)) {
                inner.restriction = None;
            }
        }
        if inner.browsers.uncertain() {
            inner.browsers.missing.clear();
        }
    }

    /// The browser itself enforces the permission. Eclipse only reports it.
    pub fn set_incognito_access(&self, prefix: &str, allowed: bool) {
        let mut inner = self.lock();
        let Some(connection) = inner.browsers.connections.get_mut(prefix) else { return };
        if connection.private_access.replace(allowed) != Some(allowed) {
            self.changes.send_modify(|count| *count += 1);
        }
    }

    pub fn set_installed_browsers(&self, installed: Vec<&'static str>) {
        let mut inner = self.lock();
        if inner.browsers.installed != installed {
            inner.browsers.installed = installed;
            self.changes.send_modify(|count| *count += 1);
        }
    }

    pub(super) fn set_up_browser(&self, inner: &mut Inner, id: &str) -> Result<(), String> {
        let browser = browsers::by_id(id).filter(|browser| browser.supported());
        let browser = browser.ok_or("Eclipse has no extension for this browser.")?;
        inner.browsers.setup.insert(browser.id, Instant::now() + SETUP);
        if inner.restriction.as_ref().is_some_and(|last| last.browser == Some(browser.id)) {
            inner.restriction = None;
        }
        Ok(())
    }
}

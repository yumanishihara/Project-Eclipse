//! Which browsers are covered by their extension, and what happens to one that is not.
//!
//! A browser without a working extension would be a way around every rule for websites. Eclipse
//! then minimizes it, during sessions and outside of them, as it does with other programs. It
//! does so only if the browser is really in use, after a period of grace, and never for a missing
//! connection while it cannot tell which browser a connection belongs to.
//!
//! | State | Restricted |
//! | --- | --- |
//! | Connected | no |
//! | Disconnected: the extension worked before | after 2 minutes of trying to reconnect |
//! | NotInstalled: it never answered | after the time that a start takes |
//! | Incomplete: private windows are not covered | after the time that a start takes |
//! | Unsupported: there is no extension | at once |
//!
//! The user can open a restricted browser for ten minutes to install or repair the extension,
//! three times. The next time is 24 hours after the last one. A working extension ends the
//! restriction immediately, and quitting Eclipse always does.

use super::*;
use crate::browsers::{self, Browser, BROWSERS};
use crate::ui::{BrowserState, BrowserStatus};
use std::time::Instant;

/// Starting a browser and its extension takes a moment.
pub const START: Duration = Duration::from_secs(20);
/// How long Eclipse waits for an extension that worked before.
pub const RECONNECT: Duration = Duration::from_secs(120);
/// The extension reports every 15 seconds. After this time without a word it does not work.
pub const SILENCE: Duration = Duration::from_secs(50);
/// How long a browser stays usable to install or repair its extension.
pub const PASS: Millis = 10 * MINUTE;
pub const PASSES: u32 = 3;
pub const PAUSE: Millis = 24 * 60 * MINUTE;

struct Connection {
    browser: Option<&'static Browser>,
    heard: Instant,
    private_access: Option<bool>,
}

#[derive(Default)]
pub(super) struct Browsers {
    connections: HashMap<String, Connection>,
    installed: Vec<&'static str>,
    /// In the foreground without being covered: the process, and since when. A new process is a
    /// new start of the browser.
    missing: HashMap<&'static str, (u32, Instant)>,
    /// For the user interface, to notice changes that happen only because time passes.
    shown: Vec<(&'static str, bool)>,
}

impl Browsers {
    pub fn count(&self) -> usize {
        self.connections.len()
    }

    /// Whether every connected browser that told it allows the extension in private windows.
    pub fn private_access(&self) -> Option<bool> {
        self.connections.values().filter_map(|connection| connection.private_access).reduce(|all, one| all && one)
    }

    fn of(&self, browser: &Browser) -> impl Iterator<Item = &Connection> {
        let id = browser.id;
        self.connections.values().filter(move |connection| connection.browser.is_some_and(|known| known.id == id))
    }

    fn answers(&self, browser: &Browser, now: Instant) -> bool {
        self.of(browser).any(|connection| now.saturating_duration_since(connection.heard) < SILENCE)
    }

    fn private_access_of(&self, browser: &Browser) -> Option<bool> {
        self.of(browser).filter_map(|connection| connection.private_access).reduce(|all, one| all && one)
    }

    /// Whether some connection could belong to any browser.
    fn uncertain(&self) -> bool {
        self.connections.values().any(|connection| connection.browser.is_none())
    }

    /// Returns whether a browser stopped or began to answer since the last call.
    pub fn time_passed(&mut self, now: Instant) -> bool {
        let states = BROWSERS.iter().map(|browser| (browser.id, self.answers(browser, now))).collect();
        std::mem::replace(&mut self.shown, states) != self.shown
    }
}

impl Inner {
    fn browser_record(&self, id: &str) -> Option<&BrowserRecord> {
        self.state.browsers.iter().find(|record| record.id == id)
    }

    fn browser_record_mut(&mut self, id: &str) -> &mut BrowserRecord {
        let records = &mut self.state.browsers;
        let index = records.iter().position(|record| record.id == id).unwrap_or_else(|| {
            records.push(BrowserRecord { id: id.into(), ..Default::default() });
            records.len() - 1
        });
        &mut records[index]
    }

    fn browser_state(&self, browser: &Browser, now: Instant) -> BrowserState {
        if !browser.supported() {
            BrowserState::Unsupported
        } else if self.browsers.answers(browser, now) {
            match self.browsers.private_access_of(browser) {
                Some(false) => BrowserState::Incomplete,
                _ => BrowserState::Connected,
            }
        } else if self.browser_record(browser.id).is_some_and(|record| record.installed) {
            BrowserState::Disconnected
        } else {
            BrowserState::NotInstalled
        }
    }

    /// Whether the browser may be restricted in this state at all.
    fn is_uncovered(&self, browser: &Browser, now: Instant) -> bool {
        match self.browser_state(browser, now) {
            BrowserState::Connected => false,
            BrowserState::Disconnected | BrowserState::NotInstalled => !self.browsers.uncertain(),
            BrowserState::Incomplete | BrowserState::Unsupported => true,
        }
    }

    /// Notes that a browser is in use. Afterwards `uncovered_browser` can tell how long already.
    pub(super) fn observe_browser(&mut self, app: &str, process: u32, now: Instant) {
        let Some(browser) = browsers::by_program(app) else { return };
        if !self.is_uncovered(browser, now) {
            self.browsers.missing.remove(browser.id);
        } else if self.browsers.missing.get(browser.id).is_none_or(|(known, _)| *known != process) {
            self.browsers.missing.insert(browser.id, (process, now));
        }
    }

    fn pass_left(&self, id: &str, now: Millis) -> Option<Millis> {
        // The clock may have been set back meanwhile.
        let left = (self.browser_record(id)?.pass_until? - now).min(PASS);
        (left > 0).then_some(left)
    }

    /// Why this browser cannot be used now.
    pub(super) fn uncovered_browser(&self, app: &str, now: Instant) -> Option<String> {
        let browser = browsers::by_program(app)?;
        let (_, since) = self.browsers.missing.get(browser.id)?;
        let state = self.browser_state(browser, now);
        let grace = match state {
            BrowserState::Connected => return None,
            BrowserState::Disconnected => RECONNECT,
            BrowserState::NotInstalled | BrowserState::Incomplete => START,
            BrowserState::Unsupported => Duration::ZERO,
        };
        if !self.state.onboarded
            || now.saturating_duration_since(*since) < grace
            || self.pass_left(browser.id, now_ms()).is_some()
        {
            return None;
        }
        let name = browser.name;
        Some(match state {
            BrowserState::Incomplete => format!(
                "{name} does not allow Eclipse in {} windows, so Eclipse cannot cover them. Allow it in the settings \
                 of the extension.",
                browser.private_name
            ),
            BrowserState::Unsupported => {
                format!("Eclipse does not support {name} and cannot cover websites in it. Use another browser.")
            }
            BrowserState::Disconnected => {
                format!("The extension of Eclipse in {name} does not answer. Turn it on or install it again.")
            }
            _ => format!("{name} has no extension of Eclipse, so websites in it cannot be covered. Install it first."),
        })
    }

    pub(super) fn browser_statuses(&self, wall: Millis, now: Instant) -> Vec<BrowserStatus> {
        let status = |browser: &'static Browser| {
            let state = self.browser_state(browser, now);
            if !self.browsers.installed.contains(&browser.id) && !self.browsers.answers(browser, now) {
                return None;
            }
            let record = self.browser_record(browser.id).cloned().unwrap_or_default();
            let over = record.reset_at.is_none_or(|reset| reset <= wall);
            let passes_left = if over { PASSES } else { PASSES.saturating_sub(record.passes) };
            Some(BrowserStatus {
                id: browser.id,
                name: browser.name,
                firefox: browser.family == browsers::Family::Firefox,
                private_name: browser.private_name,
                extensions_page: browser.extensions_page,
                state,
                private_access: self.browsers.private_access_of(browser),
                restricted: self.state.onboarded
                    && self.is_uncovered(browser, now)
                    && self.pass_left(browser.id, wall).is_none(),
                setup_seconds: self.pass_left(browser.id, wall).map(|left| left as u64 / 1000),
                passes_left,
                passes_again: record.reset_at.filter(|_| passes_left == 0),
            })
        };
        BROWSERS.iter().filter_map(status).collect()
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
        let mut learned = false;
        for browser in BROWSERS.iter().filter(|browser| browser.supported()) {
            if !inner.browsers.answers(browser, now) {
                continue;
            }
            let covered = inner.browser_state(browser, now) == BrowserState::Connected;
            let record = inner.browser_record_mut(browser.id);
            learned |= !std::mem::replace(&mut record.installed, true);
            if covered {
                // An unfinished pass would otherwise allow to remove the extension again at once.
                if inner.browsers.private_access_of(browser) == Some(true) {
                    let record = inner.browser_record_mut(browser.id);
                    learned |= record.pass_until.take().is_some();
                }
                inner.browsers.missing.remove(browser.id);
                if inner.restriction.as_ref().is_some_and(|last| last.browser == Some(browser.id)) {
                    inner.restriction = None;
                }
            }
        }
        if inner.browsers.uncertain() {
            let unknown = |id: &str| browsers::by_id(id).is_some_and(|browser| !browser.supported());
            inner.browsers.missing.retain(|id, _| unknown(id));
        }
        if learned {
            self.save(inner);
        }
    }

    /// The browser itself enforces the permission. Eclipse only reports it.
    pub fn set_incognito_access(&self, prefix: &str, allowed: bool) {
        let mut inner = self.lock();
        let Some(connection) = inner.browsers.connections.get_mut(prefix) else { return };
        if connection.private_access.replace(allowed) != Some(allowed) {
            self.browser_answers(&mut inner);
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

    /// Also for unsupported browsers, which may be needed to get another one.
    pub(super) fn set_up_browser(&self, inner: &mut Inner, id: &str, now: Millis) -> Result<(), String> {
        let browser = browsers::by_id(id).ok_or("Eclipse does not know this browser.")?;
        if inner.pass_left(id, now).is_some() {
            return Ok(());
        }
        let record = inner.browser_record_mut(browser.id);
        // The clock may have been set back.
        record.reset_at = record.reset_at.map(|reset| reset.min(now + PASS + PAUSE));
        if record.reset_at.is_none_or(|reset| reset <= now) {
            record.passes = 0;
        }
        if record.passes >= PASSES {
            return Err(format!(
                "{} was already opened {PASSES} times without the extension. This is possible again 24 hours after \
                 the last time.",
                browser.name
            ));
        }
        record.passes += 1;
        record.pass_until = Some(now + PASS);
        record.reset_at = Some(now + PASS + PAUSE);
        if inner.restriction.as_ref().is_some_and(|last| last.browser == Some(browser.id)) {
            inner.restriction = None;
        }
        Ok(())
    }

    /// For tests: lets every connection and restriction look older.
    #[cfg(any(test, feature = "mock-provider"))]
    pub fn age_browser_passes(&self, by: Millis) {
        let mut inner = self.lock();
        for record in &mut inner.state.browsers {
            record.pass_until = record.pass_until.map(|time| time - by);
            record.reset_at = record.reset_at.map(|time| time - by);
        }
        self.save(&mut inner);
    }
}

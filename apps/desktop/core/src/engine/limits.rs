//! Daily limits: what is in use now, what is used up, and whether it can be tracked at all.

use super::*;
use crate::ui::LimitStatus;
use crate::usage::local_day;
use std::collections::HashSet;
use std::time::Instant;

/// The browser reports every five seconds while website limits exist. A report that is older
/// than this says nothing about now.
const REPORT_LIFETIME: Duration = Duration::from_secs(12);

/// The limits a browser reports for its active tab.
pub(super) struct Report {
    ids: Vec<String>,
    at: Instant,
}

impl Inner {
    pub(super) fn is_used_up(&self, limit: &UsageLimit) -> bool {
        limit.enabled && self.usage.used(&limit.id) >= Duration::from_secs(u64::from(limit.minutes_per_day) * 60)
    }

    pub(super) fn used_up(&self, kind: LimitKind) -> Vec<String> {
        if self.closing {
            return Vec::new();
        }
        let limits = self.state.limits.iter().filter(|limit| limit.kind == kind && self.is_used_up(limit));
        limits.map(|limit| limit.target.clone()).collect()
    }

    fn limit_ids(&self) -> HashSet<String> {
        self.state.limits.iter().map(|limit| limit.id.clone()).collect()
    }

    /// Why a limit does not work right now. It is not guessed whether the target is used.
    fn limit_problem(&self, limit: &UsageLimit, now: Instant) -> Option<&'static str> {
        match limit.kind {
            _ if !limit.enabled => None,
            LimitKind::Website if self.browsers.count() == 0 => {
                Some("Not tracked: no browser is connected, or it is closed.")
            }
            LimitKind::Website if !self.reports.values().any(|report| report.is_current(now)) => {
                Some("Not tracked: the extension does not report activity. Check that it is up to date.")
            }
            LimitKind::Application if !self.desktop.supported => {
                Some("Not tracked: Eclipse cannot see applications on this system.")
            }
            LimitKind::Application if !self.state.settings.application_monitoring => {
                Some("Not tracked: allow Eclipse to see the application in use first.")
            }
            _ => None,
        }
    }

    pub(super) fn limit_statuses(&self) -> Vec<LimitStatus> {
        let now = Instant::now();
        let status = |limit: &UsageLimit| LimitStatus {
            limit: limit.clone(),
            used_seconds: self.usage.used(&limit.id).as_secs(),
            used_up: self.is_used_up(limit),
            problem: self.limit_problem(limit, now),
        };
        self.state.limits.iter().map(status).collect()
    }

    /// Adds the time since the last call. Returns whether a limit is now used up or free again.
    pub(super) fn track(&mut self, wall: Millis, now: Instant) -> bool {
        let used_up =
            |inner: &Self| -> Vec<bool> { inner.state.limits.iter().map(|limit| inner.is_used_up(limit)).collect() };
        let before = used_up(self);
        self.usage.roll(&local_day(wall));
        let app = self.desktop.in_use(now).filter(|_| self.state.settings.application_monitoring);
        let mut in_use = HashSet::new();
        for limit in self.state.limits.iter().filter(|limit| limit.enabled && !self.is_used_up(limit)) {
            let active = match limit.kind {
                LimitKind::Website => {
                    self.reports.values().any(|report| report.is_current(now) && report.ids.contains(&limit.id))
                }
                LimitKind::Application => app == Some(limit.target.as_str()),
            };
            if active {
                in_use.insert(limit.id.clone());
            }
        }
        self.usage.credit(&in_use, now);
        let changed = before != used_up(self);
        if changed {
            let _ = self.usage.save(); // Repeated with the next regular save.
        }
        let known = self.limit_ids();
        self.usage.save_if_due(&known, now);
        changed
    }

    pub(super) fn save_limit(&mut self, limit: UsageLimit) -> Result<(), String> {
        let target = match limit.kind {
            LimitKind::Website => rules::normalize_pattern(&limit.target)?,
            LimitKind::Application => {
                let app = activity::normalize_app(&limit.target)?;
                if activity::app_kind(&app) == activity::AppKind::Essential {
                    return Err(format!(
                        "{} belongs to the system or to Eclipse and stays usable.",
                        limit.target.trim()
                    ));
                }
                app
            }
        };
        if !(1..=1440).contains(&limit.minutes_per_day) {
            return Err("A daily limit can be from 1 minute to 24 hours.".into());
        }
        let limits = &mut self.state.limits;
        if limits.iter().any(|other| other.id != limit.id && other.kind == limit.kind && other.target == target) {
            return Err(format!("{target} already has a limit."));
        }
        if limit.id.is_empty() {
            if limits.len() >= MAX_LIMITS {
                return Err("Remove a limit before adding more.".into());
            }
            limits.push(UsageLimit { id: new_id(), target, ..limit });
        } else {
            let existing = limits.iter_mut().find(|other| other.id == limit.id).ok_or("This limit was removed.")?;
            // The time already used belongs to the old target.
            let id = if existing.target == target && existing.kind == limit.kind { limit.id } else { new_id() };
            *existing = UsageLimit { id, target, ..limit };
        }
        Ok(())
    }
}

impl Report {
    fn is_current(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) < REPORT_LIFETIME
    }
}

impl Engine {
    /// `prefix` identifies the browser. Only identifiers of limits arrive, never addresses.
    pub fn report_activity(&self, prefix: &str, ids: Vec<String>) {
        let mut inner = self.lock();
        let now = Instant::now();
        // The time until now belongs to what was in use before.
        let changed = inner.track(now_ms(), now);
        let known = inner.reports.get(prefix).is_some_and(|report| report.is_current(now));
        inner.reports.insert(prefix.into(), Report { ids, at: now });
        if changed {
            self.announce(&mut inner, true);
        } else if !known {
            self.changes.send_modify(|count| *count += 1);
        }
    }
}

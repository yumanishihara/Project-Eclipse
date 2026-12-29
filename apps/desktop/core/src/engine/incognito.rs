//! Pages in Incognito windows.
//!
//! They follow the same rules as other pages, with one difference that must stay: **nothing
//! that AI found out about them is ever used again.** No decision enters [`DecisionCache`]
//! (crate::cache) or any other memory of answers, no decision is taken from it, an accepted
//! explanation creates no exception, and nothing appears in the window of Eclipse or in a file.
//!
//! What exists is the state of the page in use: [`Current`] holds what a dispute needs, for one
//! document in one tab. It ends when the document is left, the tab is not in use any more, the
//! tasks, rules or session change, or the browser disconnects. The next check starts from zero.
//!
//! An answer is accepted only if its ticket is still there, so a late one cannot bring anything
//! back.

use super::*;

pub(super) struct Current {
    /// Of the newest check. Older answers are dropped.
    ticket: String,
    blocked: Option<Blocked>,
}

/// Disputes have a request context of their own, so that both can run and be cancelled.
fn page_context(request_context: &str) -> &str {
    request_context.strip_suffix(":d").unwrap_or(request_context)
}

impl Engine {
    pub fn preflight_incognito(&self, page: &PageRef) -> Result<Preflight, EngineError> {
        let address = parse_page(page)?;
        let inner = self.lock();
        let context = context(&inner);
        if let Some(decision) = apply_rules(&inner, &context, page, &address, true) {
            return Ok(Preflight::Decided { decision });
        }
        if self.can_ask(&inner, &context) {
            return Ok(Preflight::Assess { revision: inner.revision });
        }
        Ok(Preflight::Decided { decision: self.fallback(&inner, None) })
    }

    fn can_ask(&self, inner: &Inner, context: &Context) -> bool {
        let settings = &inner.state.settings;
        settings.ai_enabled
            && settings.page_reading_consent
            && context.session_id.is_some()
            && !context.tasks.is_empty()
            && self.manager.is_ready()
    }

    pub async fn assess_incognito(
        &self,
        request_context: &str,
        page: &PageRef,
        content: &PageContent,
    ) -> Result<Decision, EngineError> {
        let address = parse_page(page)?;
        let ticket = new_id();
        let (input, context, revision, timeout) = {
            let mut inner = self.lock();
            let context = context(&inner);
            if let Some(decision) = apply_rules(&inner, &context, page, &address, true) {
                inner.incognito.remove(request_context);
                return Ok(decision);
            }
            if !self.can_ask(&inner, &context) {
                inner.incognito.remove(request_context);
                return Ok(self.fallback(&inner, None));
            }
            let settings = &inner.state.settings;
            let input = ClassificationInput {
                subject: Subject::Page,
                tasks: context.tasks.clone(),
                url: address.url,
                host: address.host,
                page: clean_content(content, settings.excerpt_chars as usize),
                explanation: None,
                incognito: true,
            };
            let timeout = Duration::from_secs(settings.assessment_timeout_seconds.into());
            let revision = inner.revision;
            // A block of the same document stays disputable until there is a new decision.
            let current = inner.incognito.entry(request_context.into());
            current.or_insert(Current { ticket: String::new(), blocked: None }).ticket = ticket.clone();
            (input, context, revision, timeout)
        };
        let result = self.manager.classify(request_context, &input, timeout).await;
        let mut inner = self.lock();
        let current = inner.incognito.get(request_context).is_some_and(|current| current.ticket == ticket);
        if !current || inner.revision != revision || result == Err(InferenceError::Cancelled) {
            return Err(EngineError::Superseded);
        }
        let (decision, blocked) = match result {
            Ok(label) => judged(&inner, page, input, &context, label, Source::Ai),
            Err(error) => (self.fallback(&inner, Some(error)), None),
        };
        match blocked {
            Some(_) => drop(inner.incognito.insert(request_context.into(), Current { ticket, blocked })),
            None => drop(inner.incognito.remove(request_context)),
        }
        Ok(decision)
    }

    /// Ends a request, and for an Incognito page also its current decision.
    pub fn cancel(&self, request_context: &str) {
        if self.lock().incognito.remove(request_context).is_some() {
            self.manager.cancel(&format!("{request_context}:d"));
        }
        self.manager.cancel(request_context);
    }

    pub(super) fn is_incognito(&self, request_context: &str, assessment_id: &str) -> bool {
        self.lock().disputed(request_context, assessment_id).is_some()
    }

    /// Opens the page as it is now. There is no exception that a later check could find.
    pub(super) async fn dispute_incognito(
        &self,
        request_context: &str,
        assessment_id: &str,
        explanation: &str,
    ) -> Result<DisputeResult, EngineError> {
        let explanation = explanation_text(explanation)?;
        let (mut input, timeout, revision, ticket) = {
            let inner = self.lock();
            let blocked = inner.disputed(request_context, assessment_id).ok_or(EngineError::Superseded)?;
            check_disputable(&inner, blocked)?;
            let timeout = Duration::from_secs(inner.state.settings.assessment_timeout_seconds.into());
            (
                blocked.input.clone(),
                timeout,
                inner.revision,
                inner.incognito[page_context(request_context)].ticket.clone(),
            )
        };
        input.explanation = Some(explanation);
        let result = self.manager.classify(request_context, &input, timeout).await;
        let mut inner = self.lock();
        // A newer check of the page is not answered by an explanation of the older one.
        let current = inner.incognito.get(page_context(request_context));
        let gone = !current.is_some_and(|current| current.ticket == ticket);
        if gone || inner.revision != revision || result == Err(InferenceError::Cancelled) {
            return Err(EngineError::Superseded);
        }
        let (outcome, message) = match result {
            Ok(label) if blocks(&inner.state.settings, label) => (DisputeOutcome::Rejected, REJECTED),
            Ok(_) => (
                DisputeOutcome::Accepted,
                "Accepted. This page stays open until you leave it. In Incognito windows nothing is remembered.",
            ),
            Err(_) => (
                DisputeOutcome::Provisional,
                "AI is not available to check this. This page stays open until you leave it.",
            ),
        };
        if outcome != DisputeOutcome::Rejected {
            inner.incognito.remove(page_context(request_context));
        }
        Ok(DisputeResult { outcome, message: message.into(), expires_at: None, revision })
    }

    /// Only for the status in the window of Eclipse. The browser itself enforces the permission.
    pub fn set_incognito_access(&self, prefix: &str, allowed: bool) {
        self.lock().incognito_access.insert(prefix.into(), allowed);
        self.changes.send_modify(|count| *count += 1);
    }

    /// For tests: how many Incognito pages have any state.
    #[cfg(any(test, feature = "mock-provider"))]
    pub fn incognito_pages(&self) -> usize {
        self.lock().incognito.len()
    }
}

impl Inner {
    fn disputed(&self, request_context: &str, assessment_id: &str) -> Option<&Blocked> {
        let blocked = self.incognito.get(page_context(request_context))?.blocked.as_ref()?;
        (blocked.page.assessment_id == assessment_id).then_some(blocked)
    }
}

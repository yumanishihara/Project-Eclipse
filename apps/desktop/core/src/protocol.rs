//! Messages between the Chrome extension and the desktop application.
//!
//! Request:  `{"v":1,"id":"7","type":"preflight","payload":{...}}`
//! Response: `{"v":1,"replyTo":"7","ok":true,"payload":{...}}` or
//!           `{"v":1,"replyTo":"7","ok":false,"error":{"code":"...","message":"..."}}`
//! Event:    `{"v":1,"event":"policy","payload":{...}}`

use crate::inference::PageContent;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PROTOCOL_VERSION: u64 = 1;

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct PageRef {
    pub url: String,
    /// SHA-256 of the full address, computed by the extension. It distinguishes pages
    /// that share a sanitized address, for example two YouTube videos.
    pub page_key: String,
}

/// If a message does not say it, the page is treated as an Incognito page: nothing is kept.
fn unknown_is_incognito() -> bool {
    true
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case", deny_unknown_fields)]
pub enum Body {
    GetPolicy {},
    Preflight {
        page: PageRef,
        #[serde(default = "unknown_is_incognito")]
        incognito: bool,
    },
    Assess {
        context: String,
        page: PageRef,
        content: PageContent,
        #[serde(default = "unknown_is_incognito")]
        incognito: bool,
    },
    /// Nobody needs the answer any more. For an Incognito page this also ends the current
    /// decision, because the page was closed or left.
    Cancel {
        context: String,
    },
    #[serde(rename_all = "camelCase")]
    Dispute {
        context: String,
        assessment_id: String,
        explanation: String,
    },
    OpenApp {},
    /// The user moved the older blocking switch of the extension to the application.
    TakeOverBlocking {},
    /// Whether the browser allows the extension in Incognito windows.
    #[serde(rename_all = "camelCase")]
    Browser {
        incognito_access: bool,
    },
    /// Which limited websites the active tab belongs to, by the identifiers from the policy.
    Activity {
        limits: Vec<String>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    pub id: String,
    pub body: Body,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Failure {
    /// The request's identifier, if it could be read.
    pub id: Option<String>,
    pub code: &'static str,
    pub message: String,
}

impl Failure {
    pub fn new(id: &str, code: &'static str, message: impl Into<String>) -> Self {
        Self { id: Some(id.to_string()), code, message: message.into() }
    }

    pub fn into_value(self) -> Value {
        json!({
            "v": PROTOCOL_VERSION,
            "replyTo": self.id,
            "ok": false,
            "error": { "code": self.code, "message": self.message },
        })
    }
}

/// Reads the envelope without looking at the content. The host needs only this.
pub fn envelope(data: &[u8]) -> Result<(String, Value), Failure> {
    let failure = |id: Option<String>, code, message: &str| Failure { id, code, message: message.into() };
    let value: Value =
        serde_json::from_slice(data).map_err(|_| failure(None, "malformed", "The message is not valid JSON."))?;
    let id = value.get("id").and_then(Value::as_str).filter(|id| !id.is_empty() && id.len() <= 64).map(String::from);
    if value.get("v").and_then(Value::as_u64) != Some(PROTOCOL_VERSION) {
        return Err(failure(
            id,
            "unsupported_version",
            "The extension and the desktop application use different protocol versions. Update both.",
        ));
    }
    match id {
        Some(id) => Ok((id, value)),
        None => Err(failure(None, "malformed", "The message has no identifier.")),
    }
}

pub fn parse_request(data: &[u8]) -> Result<Request, Failure> {
    let (id, mut value) = envelope(data)?;
    let known = |key: &String| matches!(key.as_str(), "v" | "id" | "type" | "payload");
    if !value.as_object().is_some_and(|message| message.keys().all(known)) {
        return Err(Failure::new(&id, "invalid_request", "The message has unknown fields."));
    }
    let mut inner = json!({ "type": value["type"].take() });
    inner["payload"] = match value["payload"].take() {
        Value::Null => json!({}),
        payload => payload,
    };
    let invalid = || Failure::new(&id, "invalid_request", "The message has an unknown type or invalid content.");
    let body: Body = serde_json::from_value(inner).map_err(|_| invalid())?;
    if !valid(&body) {
        return Err(invalid());
    }
    Ok(Request { id, body })
}

/// Length limits. The extension keeps to lower ones; these protect the application.
fn valid(body: &Body) -> bool {
    let page_ok = |page: &PageRef| {
        page.url.len() <= 4096 && page.page_key.len() == 64 && page.page_key.bytes().all(|b| b.is_ascii_hexdigit())
    };
    let context_ok = |context: &String| !context.is_empty() && context.len() <= 64;
    let short = |text: &String, limit: usize| text.chars().count() <= limit;
    match body {
        Body::GetPolicy {} | Body::OpenApp {} | Body::TakeOverBlocking {} | Body::Browser { .. } => true,
        Body::Preflight { page, .. } => page_ok(page),
        Body::Activity { limits } => {
            limits.len() <= crate::model::MAX_LIMITS && limits.iter().all(|id| !id.is_empty() && id.len() <= 64)
        }
        Body::Cancel { context } => context_ok(context),
        Body::Assess { context, page, content, .. } => {
            context_ok(context)
                && page_ok(page)
                && short(&content.title, 200)
                && content.description.iter().all(|text| short(text, 500))
                && content.headings.len() <= 15
                && content.headings.iter().all(|text| short(text, 200))
                && content.search_query.iter().all(|text| short(text, 500))
                && short(&content.excerpt, 4000)
        }
        Body::Dispute { context, assessment_id, explanation } => {
            context_ok(context) && assessment_id.len() <= 64 && short(explanation, crate::model::MAX_EXPLANATION_CHARS)
        }
    }
}

pub fn success(id: &str, payload: impl Serialize) -> Value {
    json!({ "v": PROTOCOL_VERSION, "replyTo": id, "ok": true, "payload": payload })
}

pub fn event(name: &str, payload: impl Serialize) -> Value {
    json!({ "v": PROTOCOL_VERSION, "event": name, "payload": payload })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(value: Value) -> Result<Request, Failure> {
        parse_request(value.to_string().as_bytes())
    }

    fn page() -> Value {
        json!({ "url": "https://example.com/", "pageKey": "a".repeat(64) })
    }

    #[test]
    fn valid_requests_are_parsed() {
        let request = parse(json!({ "v": 1, "id": "1", "type": "preflight", "payload": { "page": page() } })).unwrap();
        assert_eq!(request.id, "1");
        assert!(matches!(request.body, Body::Preflight { .. }));
        assert!(parse(json!({ "v": 1, "id": "2", "type": "get_policy" })).is_ok());
        assert!(parse(json!({ "v": 1, "id": "2", "type": "assess", "payload":
            { "context": "t", "page": page(), "content": { "title": "x" } } }))
        .is_ok());
        let access = json!({ "v": 1, "id": "2", "type": "browser", "payload": { "incognitoAccess": false } });
        assert_eq!(parse(access).unwrap().body, Body::Browser { incognito_access: false });
    }

    #[test]
    fn a_page_of_unknown_origin_counts_as_incognito() {
        for (said, expected) in [(None, true), (Some(true), true), (Some(false), false)] {
            let mut payload = json!({ "context": "t", "page": page(), "content": { "title": "x" } });
            said.into_iter().for_each(|value| payload["incognito"] = json!(value));
            let body = parse(json!({ "v": 1, "id": "1", "type": "assess", "payload": payload })).unwrap().body;
            assert!(matches!(body, Body::Assess { incognito, .. } if incognito == expected));
            payload.as_object_mut().unwrap().retain(|key, _| key == "page" || key == "incognito");
            let body = parse(json!({ "v": 1, "id": "1", "type": "preflight", "payload": payload })).unwrap().body;
            assert!(matches!(body, Body::Preflight { incognito, .. } if incognito == expected));
        }
    }

    #[test]
    fn malformed_requests_are_rejected_with_their_identifier() {
        for data in ["", "null", "[]", "{", "\"text\"", "{\"v\":1}"] {
            let failure = parse_request(data.as_bytes()).unwrap_err();
            assert_eq!(failure.id, None, "{data}");
        }
        for (kind, payload) in [
            ("unknown", json!({})),
            ("preflight", json!({})),
            ("preflight", json!({ "page": { "url": "https://example.com/", "pageKey": "short" } })),
            ("preflight", json!({ "page": page(), "extra": 1 })),
            ("cancel", json!({ "context": "" })),
            ("browser", json!({ "incognitoAccess": "yes" })),
            ("preflight", json!({ "page": page(), "incognito": null })),
            ("assess", json!({ "context": "t", "page": page(), "content": { "title": "x".repeat(201) } })),
            ("assess", json!({ "context": "t", "page": page(), "content": { "title": "x", "password": "y" } })),
            ("dispute", json!({ "context": "t", "assessmentId": "1", "explanation": "x".repeat(501) })),
        ] {
            let failure = parse(json!({ "v": 1, "id": "9", "type": kind, "payload": payload })).unwrap_err();
            assert_eq!((failure.id.as_deref(), failure.code), (Some("9"), "invalid_request"), "{kind}");
        }
        let failure = parse(json!({ "v": 1, "id": "9", "type": "get_policy", "admin": true })).unwrap_err();
        assert_eq!((failure.id.as_deref(), failure.code), (Some("9"), "invalid_request"));
    }

    #[test]
    fn other_protocol_versions_are_refused() {
        for version in [json!(0), json!(2), json!("1"), Value::Null] {
            let failure = parse(json!({ "v": version, "id": "3", "type": "get_policy" })).unwrap_err();
            assert_eq!((failure.id.as_deref(), failure.code), (Some("3"), "unsupported_version"));
        }
    }
}

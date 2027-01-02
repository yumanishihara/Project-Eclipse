//! Deterministic website rules and their priority.
//!
//! Priority, first match wins:
//!
//! 1. Nothing of the following applies now: allow.
//! 2. An entry of the blocklist that applies now: block. Neither AI, a whitelist entry nor a dispute overrides it.
//! 3. Used-up daily limit: block, also outside sessions. The user set it, so nothing
//!    overrides it either.
//! 4. Private website where it may not be assessed, see [`RuleInput::exempt`]: allow.
//! 5. Whitelist: allow without AI.
//! 6. Valid override from a dispute: allow.
//! 7. Everything else needs an assessment (cache, AI, then the traditional fallback),
//!    which the engine performs because it needs page content.
//!
//! A private website ([`is_private`]) is never read. Under rule 7 only its host name is assessed,
//! see [`visible_address`].

use serde::{Deserialize, Serialize};
use std::net::IpAddr;
use url::{Host, Url};

/// A page address without credentials, query or fragment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageAddress {
    pub url: String,
    pub host: String,
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RuleMatch {
    Inactive,
    Strict,
    Limit,
    Privacy,
    Whitelist,
    Override,
    None,
}

pub struct RuleInput<'a> {
    /// Pages are compared with a task, or wait for one.
    pub active: bool,
    /// The entries of the blocklist that apply now.
    pub strict: &'a [String],
    /// Websites whose daily limit is used up.
    pub limited: &'a [String],
    pub whitelist: &'a [String],
    /// A private website in a situation in which not even its name is assessed.
    pub exempt: bool,
    pub has_override: bool,
}

pub fn evaluate(input: &RuleInput, page: &PageAddress) -> RuleMatch {
    if matches_any(input.strict, page) {
        RuleMatch::Strict
    } else if matches_any(input.limited, page) {
        RuleMatch::Limit
    } else if !input.active {
        RuleMatch::Inactive
    } else if input.exempt {
        RuleMatch::Privacy
    } else if matches_any(input.whitelist, page) {
        RuleMatch::Whitelist
    } else if input.has_override {
        RuleMatch::Override
    } else {
        RuleMatch::None
    }
}

/// Parses and sanitizes an address. Returns `None` for anything but HTTP(S).
pub fn parse_address(raw: &str) -> Option<PageAddress> {
    if raw.len() > 4096 {
        return None;
    }
    let mut url = Url::parse(raw).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    if host.is_empty() {
        return None;
    }
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    Some(PageAddress { path: url.path().to_string(), url: url.to_string(), host })
}

pub const MAX_PATTERN_CHARS: usize = 300;

/// Turns user input such as `https://www.Example.com/news/` into `example.com/news`.
pub fn normalize_pattern(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let invalid = || format!("\"{}\" is not a website address.", crate::util::clean_text(trimmed, 60));
    if trimmed.is_empty() || trimmed.len() > MAX_PATTERN_CHARS || trimmed.chars().any(char::is_whitespace) {
        return Err(invalid());
    }
    let without_scheme = match trimmed.split_once("://") {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("http") || scheme.eq_ignore_ascii_case("https") => rest,
        Some(_) => return Err(invalid()),
        None => trimmed,
    };
    let without_wildcard = without_scheme.strip_prefix("*.").unwrap_or(without_scheme);
    let address = parse_address(&format!("https://{without_wildcard}")).ok_or_else(invalid)?;
    let host = address.host.strip_prefix("www.").filter(|rest| rest.contains('.')).unwrap_or(&address.host);
    let is_ip = matches!(Host::parse(host), Ok(Host::Ipv4(_) | Host::Ipv6(_)));
    let valid_name = host.contains('.') && host.split('.').all(|label| !label.is_empty());
    // The characters are limited because patterns become Chrome filter rules.
    if !(is_ip || host == "localhost" || valid_name)
        || (!is_ip && !host.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_')))
    {
        return Err(invalid());
    }
    let path = address.path.trim_end_matches('/').to_ascii_lowercase();
    if !path.is_ascii() || path.contains(['*', '|', '^']) {
        return Err(invalid());
    }
    // Escaped characters can make it longer than what the user typed. The limit keeps the
    // largest possible policy below the limit for one message.
    if host.len() + path.len() > MAX_PATTERN_CHARS {
        return Err("This address is too long. Use only its beginning.".into());
    }
    Ok(format!("{host}{path}"))
}

/// A domain also covers its subdomains, a path also everything below it. The path ends at
/// the end of the address or at a character that Chrome's `^` treats as a separator, so that
/// this function, the extension's copy and Chrome's rules agree. The scheme, port, query and
/// fragment do not matter. `tests/fixtures/url-matching.json` covers all three.
pub fn matches(pattern: &str, page: &PageAddress) -> bool {
    let (domain, path) = match pattern.find('/') {
        Some(index) => pattern.split_at(index),
        None => (pattern, ""),
    };
    let host_matches =
        page.host == domain || page.host.strip_suffix(domain).is_some_and(|prefix| prefix.ends_with('.'));
    if !host_matches || path.is_empty() {
        return host_matches;
    }
    let page_path = page.path.to_ascii_lowercase();
    let continues = |c: char| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.' | '%');
    page_path.strip_prefix(path).is_some_and(|rest| !rest.starts_with(continues))
}

pub fn matches_any(patterns: &[String], page: &PageAddress) -> bool {
    patterns.iter().any(|pattern| matches(pattern, page))
}

/// Well-known places for private messages, money, health and credentials. The list
/// cannot be complete. Users add their own entries to the privacy list.
const SENSITIVE_SITES: &[&str] = &[
    // Mail and messages
    "mail.google.com",
    "chat.google.com",
    "messages.google.com",
    "outlook.com",
    "outlook.live.com",
    "outlook.office.com",
    "outlook.office365.com",
    "teams.microsoft.com",
    "teams.live.com",
    "mail.yahoo.com",
    "mail.proton.me",
    "icloud.com",
    "web.whatsapp.com",
    "web.telegram.org",
    "messenger.com",
    "facebook.com/messages",
    "instagram.com/direct",
    "x.com/messages",
    "x.com/i/chat",
    "discord.com/channels/@me",
    "linkedin.com/messaging",
    "reddit.com/message",
    "chat.reddit.com",
    "app.slack.com",
    // Accounts and passwords
    "accounts.google.com",
    "myaccount.google.com",
    "passwords.google.com",
    "login.microsoftonline.com",
    "login.live.com",
    "account.microsoft.com",
    "appleid.apple.com",
    "1password.com",
    "bitwarden.com",
    "lastpass.com",
    "dashlane.com",
    "keepersecurity.com",
    "okta.com",
    "duosecurity.com",
    // Money
    "paypal.com",
    "venmo.com",
    "wise.com",
    "stripe.com",
    "chase.com",
    "wellsfargo.com",
    "citi.com",
    "capitalone.com",
    "americanexpress.com",
    "fidelity.com",
    "schwab.com",
    "vanguard.com",
    "robinhood.com",
    "coinbase.com",
    "intuit.com",
    // Health and government
    "mychart.com",
    "mychart.org",
    "healthcare.gov",
    "irs.gov",
    "ssa.gov",
    "login.gov",
    "id.me",
];

const SENSITIVE_LABELS: &[&str] = &[
    "account", "accounts", "auth", "banking", "email", "login", "mail", "mychart", "oauth", "patient", "secure",
    "signin", "sso", "webmail",
];

const SENSITIVE_SEGMENTS: &[&str] = &[
    "account",
    "accounts",
    "billing",
    "checkout",
    "inbox",
    "log-in",
    "login",
    "oauth",
    "oauth2",
    "password",
    "payment",
    "payments",
    "reset-password",
    "sign-in",
    "signin",
    "signup",
];

/// Whether the page belongs to the registered private websites: the built-in list and the
/// entries of the user.
pub fn is_private(own: &[String], builtin: bool, page: &PageAddress) -> bool {
    matches_any(own, page) || (builtin && is_sensitive(page))
}

/// All that Eclipse uses of the address of a private website: the host name. An address without
/// one, such as `http://192.168.0.2:8080/admin`, is used as a whole instead. Credentials, query
/// and fragment are already gone, and the extension cuts the path at anything like a token.
pub fn visible_address(page: &PageAddress) -> &str {
    match Host::parse(&page.host) {
        Ok(Host::Domain(_)) => &page.host,
        _ => &page.url,
    }
}

pub fn is_sensitive(page: &PageAddress) -> bool {
    if is_private_host(&page.host) || SENSITIVE_SITES.iter().any(|site| matches(site, page)) {
        return true;
    }
    let labels: Vec<&str> = page.host.split('.').collect();
    // Everything but the top-level domain, so that "example.bank" is covered separately.
    let names = &labels[..labels.len().saturating_sub(1)];
    let subdomains = &labels[..labels.len().saturating_sub(2)];
    if labels.last() == Some(&"bank")
        || names.iter().any(|label| label.starts_with("bank") || label.ends_with("bank"))
        || subdomains.iter().any(|label| SENSITIVE_LABELS.contains(label))
    {
        return true;
    }
    page.path.split('/').any(|segment| SENSITIVE_SEGMENTS.contains(&segment.to_ascii_lowercase().as_str()))
}

fn is_private_host(host: &str) -> bool {
    match host.trim_start_matches('[').trim_end_matches(']').parse::<IpAddr>() {
        Ok(IpAddr::V4(ip)) => ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_unspecified(),
        Ok(IpAddr::V6(ip)) => {
            let first = ip.segments()[0];
            ip.is_loopback() || ip.is_unspecified() || (first & 0xfe00) == 0xfc00 || (first & 0xffc0) == 0xfe80
        }
        Err(_) => {
            !host.contains('.')
                || [".localhost", ".local", ".internal", ".lan", ".home.arpa", ".corp"]
                    .iter()
                    .any(|suffix| host.ends_with(suffix))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str) -> PageAddress {
        parse_address(url).unwrap()
    }

    fn list(entries: &[&str]) -> Vec<String> {
        entries.iter().map(|entry| normalize_pattern(entry).unwrap()).collect()
    }

    fn input<'a>(strict: &'a [String], whitelist: &'a [String], exempt: bool) -> RuleInput<'a> {
        RuleInput { active: true, strict, limited: &[], whitelist, exempt, has_override: false }
    }

    #[test]
    fn patterns_are_normalized() {
        for (raw, expected) in [
            ("https://www.YouTube.com/", "youtube.com"),
            ("youtube.com/Shorts/", "youtube.com/shorts"),
            ("*.example.co.uk", "example.co.uk"),
            ("http://user:secret@example.com:8080/a?token=1#x", "example.com/a"),
            ("münchen.de", "xn--mnchen-3ya.de"),
            ("127.0.0.1", "127.0.0.1"),
            ("www.com", "www.com"),
        ] {
            assert_eq!(normalize_pattern(raw).as_deref(), Ok(expected), "{raw}");
        }
        for raw in ["", "com", "two words.com", "javascript:alert(1)", "file:///etc/passwd", "a..b", "example.com/a*b"]
        {
            assert!(normalize_pattern(raw).is_err(), "{raw}");
        }
    }

    #[test]
    fn matching_respects_domain_and_path_boundaries() {
        assert!(matches("youtube.com", &page("https://m.youtube.com/watch?v=1")));
        assert!(!matches("youtube.com", &page("https://notyoutube.com/")));
        assert!(!matches("youtube.com", &page("https://youtube.com.evil.test/")));
        assert!(matches("youtube.com/shorts", &page("https://www.youtube.com/Shorts/abc")));
        assert!(!matches("youtube.com/shorts", &page("https://www.youtube.com/shortsale")));
        assert!(matches("example.com", &page("https://example.com./")));
    }

    #[test]
    fn the_extension_and_the_application_match_the_same_addresses() {
        #[derive(serde::Deserialize)]
        struct Case {
            pattern: String,
            url: String,
            matches: bool,
        }
        let cases: Vec<Case> =
            serde_json::from_str(include_str!("../../../../tests/fixtures/url-matching.json")).unwrap();
        for Case { pattern, url, matches: expected } in cases {
            assert_eq!(normalize_pattern(&pattern).as_deref(), Ok(pattern.as_str()));
            assert_eq!(parse_address(&url).is_some_and(|page| matches(&pattern, &page)), expected, "{pattern} {url}");
        }
    }

    #[test]
    fn addresses_lose_secrets() {
        let address = page("https://user:pw@example.com/a?token=secret#frag");
        assert_eq!(address.url, "https://example.com/a");
        for bad in ["ftp://example.com", "chrome://settings", "about:blank", "nonsense"] {
            assert!(parse_address(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn priority_is_strict_privacy_whitelist_override() {
        let sites = list(&["example.com"]);
        let none = Vec::new();
        let target = page("https://example.com/");
        assert_eq!(evaluate(&input(&sites, &sites, true), &target), RuleMatch::Strict);
        assert_eq!(evaluate(&input(&none, &sites, true), &target), RuleMatch::Privacy);
        assert_eq!(evaluate(&input(&none, &sites, false), &target), RuleMatch::Whitelist);
        assert_eq!(evaluate(&input(&none, &none, false), &target), RuleMatch::None);
        let mut overridden = input(&none, &none, false);
        overridden.has_override = true;
        assert_eq!(evaluate(&overridden, &target), RuleMatch::Override);
        let mut strict = input(&sites, &none, false);
        strict.has_override = true;
        assert_eq!(evaluate(&strict, &target), RuleMatch::Strict);
    }

    #[test]
    fn of_a_private_website_only_the_host_name_is_used() {
        let own = list(&["own.example/inbox"]);
        for (url, private, visible) in [
            ("https://user:pw@mail.google.com:8443/mail/u/0?token=x#inbox/1", true, "mail.google.com"),
            ("https://own.example/inbox/7", true, "own.example"),
            ("https://own.example/blog", false, "own.example"),
            ("http://localhost:3000/a", true, "localhost"),
            // Without a host name the address is used, without its secrets.
            ("http://user:pw@192.168.0.2:8080/admin?token=x#y", true, "http://192.168.0.2:8080/admin"),
            ("http://[::1]/a?b", true, "http://[::1]/a"),
        ] {
            let target = page(url);
            assert_eq!((is_private(&own, true, &target), visible_address(&target)), (private, visible), "{url}");
        }
    }

    #[test]
    fn without_a_session_only_entries_that_always_apply_block() {
        let sites = list(&["example.com"]);
        let none = Vec::new();
        let mut inactive = input(&none, &none, false);
        inactive.active = false;
        assert_eq!(evaluate(&inactive, &page("https://example.com/")), RuleMatch::Inactive);
        inactive.strict = &sites;
        assert_eq!(evaluate(&inactive, &page("https://example.com/")), RuleMatch::Strict);
        assert_eq!(evaluate(&inactive, &page("https://other.test/")), RuleMatch::Inactive);
    }

    #[test]
    fn a_used_up_limit_applies_everywhere_but_behind_the_blocklist() {
        let sites = list(&["example.com"]);
        let none = Vec::new();
        let target = page("https://example.com/");
        for session_active in [true, false] {
            let mut limited = input(&none, &sites, true);
            limited.limited = &sites;
            limited.has_override = true;
            limited.active = session_active;
            assert_eq!(evaluate(&limited, &target), RuleMatch::Limit);
            limited.strict = &sites;
            assert_eq!(evaluate(&limited, &target), RuleMatch::Strict);
        }
    }

    #[test]
    fn sensitive_pages_are_recognized() {
        for url in [
            "https://mail.google.com/mail/u/0/",
            "https://www.bankofamerica.com/",
            "https://online.mybank.com/x",
            "https://login.example.com/",
            "https://example.com/checkout/step-1",
            "http://localhost:3000/",
            "http://192.168.1.1/",
            "http://[::1]/",
            "http://printer/",
            "https://nas.local/",
            "https://x.com/messages/1",
        ] {
            assert!(is_sensitive(&page(url)), "{url}");
        }
        for url in [
            "https://www.youtube.com/watch",
            "https://en.wikipedia.org/wiki/Bank",
            "https://x.com/home",
            "https://mail.com/news",
            "http://8.8.8.8/",
        ] {
            assert!(!is_sensitive(&page(url)), "{url}");
        }
    }
}

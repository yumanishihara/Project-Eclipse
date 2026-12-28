//! Small helpers shared by several modules.

use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};

/// Milliseconds since the Unix epoch.
pub type Millis = i64;

pub fn now_ms() -> Millis {
    chrono::Utc::now().timestamp_millis()
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// A random hexadecimal identifier. `bytes` is the amount of entropy.
pub fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    getrandom::fill(&mut buffer).expect("the operating system must provide random numbers");
    hex(&buffer)
}

pub fn new_id() -> String {
    random_hex(12)
}

pub fn sha256_hex(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

/// Keyed digest over length-prefixed parts, so that parts cannot run into each other.
pub fn keyed_digest(key: &str, parts: &[&str]) -> String {
    let mut mac = <Hmac<Sha256> as Mac>::new_from_slice(key.as_bytes()).expect("HMAC accepts any key length");
    for part in parts {
        mac.update(&(part.len() as u64).to_le_bytes());
        mac.update(part.as_bytes());
    }
    hex(&mac.finalize().into_bytes())
}

/// Compares two strings without leaking the position of the first difference.
pub fn constant_time_eq(left: &str, right: &str) -> bool {
    left.len() == right.len() && left.bytes().zip(right.bytes()).fold(0u8, |acc, (a, b)| acc | (a ^ b)) == 0
}

/// Collapses whitespace, removes control characters and limits the length in characters.
pub fn clean_text(value: &str, limit: usize) -> String {
    let mut out = String::new();
    let mut count = 0;
    for word in value.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty()) {
        if count > 0 {
            if count + 1 >= limit {
                break;
            }
            out.push(' ');
            count += 1;
        }
        for c in word.chars() {
            if count >= limit {
                return out;
            }
            out.push(c);
            count += 1;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clean_text_collapses_and_limits() {
        assert_eq!(clean_text("  a \n\t b\u{0}c  ", 100), "a b c");
        assert_eq!(clean_text("abcdef", 3), "abc");
        assert_eq!(clean_text("ab cd", 3), "ab");
        assert_eq!(clean_text("日本語テスト", 2), "日本");
    }

    #[test]
    fn digest_parts_are_separated() {
        assert_ne!(keyed_digest("k", &["ab", "c"]), keyed_digest("k", &["a", "bc"]));
        assert!(constant_time_eq("abc", "abc"));
        assert!(!constant_time_eq("abc", "abd"));
        assert!(!constant_time_eq("abc", "ab"));
    }
}

//! Native Messaging Host registration for Chrome.

use serde_json::{json, Value};
use std::io;
use std::path::{Path, PathBuf};

pub const HOST_NAME: &str = "com.project_eclipse.host";

/// ID of the unpacked extension, derived from the public `key` in its manifest.
pub const EXTENSION_ID: &str = "cbocghicghjojfcaffnadabfpgmijnmg";

pub fn host_file_name() -> &'static str {
    if cfg!(windows) {
        "eclipse-native-host.exe"
    } else {
        "eclipse-native-host"
    }
}

pub fn valid_extension_id(id: &str) -> bool {
    id.len() == 32 && id.bytes().all(|byte| (b'a'..=b'p').contains(&byte))
}

pub fn origin(id: &str) -> String {
    format!("chrome-extension://{id}/")
}

pub fn origin_allowed(origin: &str, extra_ids: &[String]) -> bool {
    let id = origin.strip_prefix("chrome-extension://").map(|rest| rest.trim_end_matches('/'));
    id.is_some_and(|id| id == EXTENSION_ID || extra_ids.iter().any(|extra| extra == id))
}

pub fn host_manifest(host: &Path, extra_ids: &[String]) -> Value {
    let mut origins = vec![origin(EXTENSION_ID)];
    origins.extend(extra_ids.iter().filter(|id| valid_extension_id(id)).map(|id| origin(id)));
    json!({
        "name": HOST_NAME,
        "description": "Connects the Project Eclipse extension to the desktop application",
        "path": host,
        "type": "stdio",
        "allowed_origins": origins,
    })
}

/// Tells Chrome where the host is. Works for the current user only and needs no
/// administrator rights. Safe to repeat; it also repairs a moved installation.
pub fn register(host: &Path, data_dir: &Path, extra_ids: &[String]) -> io::Result<PathBuf> {
    if !host.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "The messaging host program is missing."));
    }
    crate::platform::create_private_dir(data_dir)?;
    let json = serde_json::to_vec_pretty(&host_manifest(host, extra_ids))?;
    crate::platform::install_host_manifest(HOST_NAME, data_dir, &json)
}

pub fn unregister(data_dir: &Path) -> io::Result<()> {
    crate::platform::remove_host_manifest(HOST_NAME, data_dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_extensions_are_allowed() {
        let extra = vec!["b".repeat(32)];
        assert!(valid_extension_id(EXTENSION_ID));
        assert!(origin_allowed(&origin(EXTENSION_ID), &[]));
        assert!(origin_allowed(&origin(&extra[0]), &extra));
        assert!(!origin_allowed(&origin(&extra[0]), &[]));
        assert!(!origin_allowed("https://example.com/", &extra));
        assert!(!origin_allowed("", &extra));
        assert!(!valid_extension_id("*"));
        let manifest = host_manifest(Path::new("/x/host"), &["*".into(), extra[0].clone()]);
        assert_eq!(manifest["allowed_origins"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn the_id_belongs_to_the_key_in_the_extension_manifest() {
        let manifest = include_str!("../../../chrome-extension/manifest.json");
        let manifest: Value = serde_json::from_str(manifest).unwrap();
        let der = decode_base64(manifest["key"].as_str().unwrap());
        let id: String = crate::util::sha256_hex(&der)[..32]
            .chars()
            .map(|c| (b'a' + c.to_digit(16).unwrap() as u8) as char)
            .collect();
        assert_eq!(id, EXTENSION_ID);
    }

    fn decode_base64(text: &str) -> Vec<u8> {
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        let (mut out, mut bits, mut count) = (Vec::new(), 0u32, 0);
        for byte in text.bytes().filter(|byte| *byte != b'=') {
            bits = (bits << 6) | alphabet.iter().position(|letter| *letter == byte).unwrap() as u32;
            count += 6;
            if count >= 8 {
                count -= 8;
                out.push((bits >> count) as u8);
            }
        }
        out
    }
}

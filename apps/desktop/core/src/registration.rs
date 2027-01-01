//! Registration of the Native Messaging Host with every known browser.

use crate::browsers::{Family, BROWSERS};
use serde_json::{json, Value};
use std::io;
use std::path::{Path, PathBuf};

pub const HOST_NAME: &str = "com.project_eclipse.host";

/// Fixed in the manifest for Firefox.
pub const FIREFOX_ID: &str = "eclipse@project-eclipse.app";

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
    origin == FIREFOX_ID || id.is_some_and(|id| id == EXTENSION_ID || extra_ids.iter().any(|extra| extra == id))
}

/// Who started the host, from its arguments. Chromium passes the origin of the extension.
/// Firefox passes the path of the manifest and then the identifier of the extension.
pub fn caller(arguments: &[String]) -> Option<String> {
    let firefox = arguments.get(1).filter(|id| *id == FIREFOX_ID);
    arguments.first().filter(|origin| origin.starts_with("chrome-extension://")).or(firefox).cloned()
}

pub fn host_manifest(host: &Path, family: Family, extra_ids: &[String]) -> Value {
    let mut manifest = json!({
        "name": HOST_NAME,
        "description": "Connects the Project Eclipse extension to the desktop application",
        "path": host,
        "type": "stdio",
    });
    if family == Family::Firefox {
        manifest["allowed_extensions"] = json!([FIREFOX_ID]);
    } else {
        let mut origins = vec![origin(EXTENSION_ID)];
        origins.extend(extra_ids.iter().filter(|id| valid_extension_id(id)).map(|id| origin(id)));
        manifest["allowed_origins"] = json!(origins);
    }
    manifest
}

fn manifest_file(data_dir: &Path, family: Family) -> PathBuf {
    let suffix = if family == Family::Firefox { ".firefox" } else { "" };
    data_dir.join(format!("{HOST_NAME}{suffix}.json"))
}

/// Tells the browsers where the host is. Works for the current user only and needs no
/// administrator rights. Profiles and security settings of the browsers are not changed. Safe
/// to repeat; it also repairs a moved installation.
pub fn register(host: &Path, data_dir: &Path, extra_ids: &[String]) -> io::Result<()> {
    if !host.is_file() {
        return Err(io::Error::new(io::ErrorKind::NotFound, "The messaging host program is missing."));
    }
    crate::platform::create_private_dir(data_dir)?;
    for browser in BROWSERS.iter().filter(|browser| browser.supported()) {
        let json = serde_json::to_vec_pretty(&host_manifest(host, browser.family, extra_ids))?;
        let file = manifest_file(data_dir, browser.family);
        crate::store::write_atomic(&file, &json)?;
        crate::platform::register_host(browser, HOST_NAME, &file, &json)?;
    }
    Ok(())
}

pub fn unregister(data_dir: &Path) -> io::Result<()> {
    for browser in BROWSERS.iter().filter(|browser| browser.supported()) {
        let _ = std::fs::remove_file(manifest_file(data_dir, browser.family));
        crate::platform::unregister_host(browser, HOST_NAME)?;
    }
    Ok(())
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
        let manifest = host_manifest(Path::new("/x/host"), Family::Chromium, &["*".into(), extra[0].clone()]);
        assert_eq!(manifest["allowed_origins"].as_array().unwrap().len(), 2);
        let manifest = host_manifest(Path::new("/x/host"), Family::Firefox, &extra);
        assert_eq!(manifest["allowed_extensions"], json!([FIREFOX_ID]));
        assert!(manifest.get("allowed_origins").is_none());
    }

    #[test]
    fn the_caller_is_recognized() {
        let caller = |arguments: &[&str]| caller(&arguments.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(caller(&[&origin(EXTENSION_ID), "--parent-window=0"]), Some(origin(EXTENSION_ID)));
        assert_eq!(caller(&["/x/host.json", FIREFOX_ID]).as_deref(), Some(FIREFOX_ID));
        assert!(origin_allowed(FIREFOX_ID, &[]));
        for other in [&["/x/host.json", "other@example.org"][..], &["--help"], &[]] {
            assert_eq!(caller(other), None);
        }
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

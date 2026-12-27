//! Reads the header of a GGUF file to reject wrong files before starting llama.cpp.

use super::ModelInfo;
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const MAX_KEYS: u64 = 4096;
const MAX_STRING: u64 = 1 << 20;
const MAX_ARRAY: u64 = 1 << 24;

pub fn inspect(path: &Path) -> Result<ModelInfo, String> {
    let metadata = std::fs::metadata(path).map_err(|_| "The model file was not found.")?;
    if !metadata.is_file() {
        return Err("The model path is not a file.".into());
    }
    let header = File::open(path)
        .map_err(|_| "The model file could not be opened.".to_string())
        .and_then(|file| read_header(BufReader::new(file)))?;
    let architecture = header.get("general.architecture").cloned().ok_or("The model file names no architecture.")?;
    let kind = header.get("general.type").map(String::as_str).unwrap_or("model");
    if architecture == "clip" || kind == "mmproj" {
        return Err("This is the vision part of a model. Select the main model file.".into());
    }
    if matches!(kind, "adapter" | "imatrix" | "vocab") {
        return Err("This file is not a complete model.".into());
    }
    let file_name = path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |time| time.as_secs());
    Ok(ModelInfo {
        name: file_name.clone(),
        size_mib: metadata.len() / (1024 * 1024),
        fingerprint: crate::util::sha256_hex(
            format!("{file_name}|{architecture}|{}|{modified}", metadata.len()).as_bytes(),
        ),
        architecture,
    })
}

/// Returns the string values that come before the tokenizer data.
fn read_header(mut reader: impl Read + Seek) -> Result<HashMap<String, String>, String> {
    let damaged = |_| "The model file is damaged or incomplete.".to_string();
    let mut magic = [0u8; 4];
    reader.read_exact(&mut magic).map_err(damaged)?;
    if &magic != b"GGUF" {
        return Err("This is not a GGUF model file.".into());
    }
    let version = u32(&mut reader).map_err(damaged)?;
    if !(2..=3).contains(&version) {
        return Err(format!("GGUF version {version} is not supported."));
    }
    let _tensors = u64(&mut reader).map_err(damaged)?;
    let keys = u64(&mut reader).map_err(damaged)?;
    if keys > MAX_KEYS {
        return Err("The model file is damaged or incomplete.".into());
    }
    let mut values = HashMap::new();
    for _ in 0..keys {
        let key = string(&mut reader).map_err(damaged)?;
        let kind = u32(&mut reader).map_err(damaged)?;
        if kind == 8 {
            values.insert(key, string(&mut reader).map_err(damaged)?);
        } else {
            skip(&mut reader, kind, 0).map_err(damaged)?;
        }
    }
    Ok(values)
}

fn u32(reader: &mut impl Read) -> io::Result<u32> {
    let mut buffer = [0; 4];
    reader.read_exact(&mut buffer)?;
    Ok(u32::from_le_bytes(buffer))
}

fn u64(reader: &mut impl Read) -> io::Result<u64> {
    let mut buffer = [0; 8];
    reader.read_exact(&mut buffer)?;
    Ok(u64::from_le_bytes(buffer))
}

fn string(reader: &mut impl Read) -> io::Result<String> {
    let length = u64(reader)?;
    if length > MAX_STRING {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut buffer = vec![0; length as usize];
    reader.read_exact(&mut buffer)?;
    Ok(String::from_utf8_lossy(&buffer).into_owned())
}

fn skip(reader: &mut (impl Read + Seek), kind: u32, depth: u8) -> io::Result<()> {
    let size = match kind {
        0 | 1 | 7 => 1,
        2 | 3 => 2,
        4..=6 => 4,
        10..=12 => 8,
        8 => {
            let length = u64(reader)?;
            if length > MAX_STRING {
                return Err(io::ErrorKind::InvalidData.into());
            }
            length as i64
        }
        9 if depth < 4 => {
            let element = u32(reader)?;
            let count = u64(reader)?;
            if count > MAX_ARRAY {
                return Err(io::ErrorKind::InvalidData.into());
            }
            let fixed = match element {
                0 | 1 | 7 => Some(1),
                2 | 3 => Some(2),
                4..=6 => Some(4),
                10..=12 => Some(8),
                _ => None,
            };
            if let Some(size) = fixed {
                reader.seek(SeekFrom::Current(size * count as i64))?;
            } else {
                for _ in 0..count {
                    skip(reader, element, depth + 1)?;
                }
            }
            return Ok(());
        }
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    // `seek` would accept a position after the end of the file; the next read fails then.
    if size <= 16 {
        let mut buffer = [0; 16];
        reader.read_exact(&mut buffer[..size as usize])
    } else {
        reader.seek(SeekFrom::Current(size)).map(|_| ())
    }
}

#[cfg(test)]
pub(crate) fn sample(entries: &[(&str, &str)]) -> Vec<u8> {
    let mut data = b"GGUF".to_vec();
    data.extend(3u32.to_le_bytes());
    data.extend(0u64.to_le_bytes());
    data.extend((entries.len() as u64 + 2).to_le_bytes());
    let text = |data: &mut Vec<u8>, value: &str| {
        data.extend((value.len() as u64).to_le_bytes());
        data.extend(value.as_bytes());
    };
    // One number and one array of strings, which must be skipped correctly.
    text(&mut data, "general.count");
    data.extend(4u32.to_le_bytes());
    data.extend(7u32.to_le_bytes());
    text(&mut data, "tokenizer.ggml.tokens");
    data.extend(9u32.to_le_bytes());
    data.extend(8u32.to_le_bytes());
    data.extend(2u64.to_le_bytes());
    text(&mut data, "a");
    text(&mut data, "a much longer token than sixteen bytes");
    for (key, value) in entries {
        text(&mut data, key);
        data.extend(8u32.to_le_bytes());
        text(&mut data, value);
    }
    data
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(data: &[u8]) -> Result<ModelInfo, String> {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("Test-Q4_K_M.gguf");
        std::fs::write(&file, data).unwrap();
        inspect(&file)
    }

    #[test]
    fn valid_header_is_read() {
        let info = check(&sample(&[("general.architecture", "qwen35")])).unwrap();
        assert_eq!(info.architecture, "qwen35");
        assert_eq!(info.name, "Test-Q4_K_M");
    }

    #[test]
    fn wrong_files_are_rejected() {
        let good = sample(&[("general.architecture", "qwen35")]);
        assert!(check(b"MZ not a model").unwrap_err().contains("not a GGUF"));
        assert!(check(b"").is_err());
        assert!(check(&sample(&[])).unwrap_err().contains("architecture"));
        assert!(check(&sample(&[("general.architecture", "clip")])).unwrap_err().contains("vision"));
        for length in 4..good.len() {
            assert!(check(&good[..length]).is_err(), "truncated at {length}");
        }
        let mut version = good.clone();
        version[4] = 9;
        assert!(check(&version).unwrap_err().contains("version 9"));
        let mut huge = good;
        huge[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(check(&huge).is_err());
        assert!(inspect(Path::new("/nonexistent/model.gguf")).is_err());
    }
}

//! Reads the header of a GGUF file to reject wrong files before starting llama.cpp.

use super::{Layout, ModelInfo};
use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

const MAX_KEYS: u64 = 4096;
const MAX_TENSORS: u64 = 1 << 16;
const MAX_STRING: u64 = 1 << 20;
const MAX_ARRAY: u64 = 1 << 24;

/// The path, size and time of a file, and what was found in it.
type Inspected = (PathBuf, u64, Option<SystemTime>, ModelInfo);

/// Reads a file only once as long as it does not change.
#[derive(Default)]
pub struct Inspector {
    last: Mutex<Option<Inspected>>,
    #[cfg(test)]
    reads: std::sync::atomic::AtomicUsize,
}

impl Inspector {
    pub fn inspect(&self, path: &Path) -> Result<ModelInfo, String> {
        let current = std::fs::metadata(path).ok().map(|file| (file.len(), file.modified().ok()));
        let mut last = self.last.lock().unwrap();
        if let (Some((size, modified)), Some((known, old_size, old_modified, info))) = (current, &*last) {
            // Without a time a replaced file could not be noticed.
            if known == path && *old_size == size && *old_modified == modified && modified.is_some() {
                return Ok(info.clone());
            }
        }
        *last = None;
        #[cfg(test)]
        self.reads.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let info = inspect(path)?;
        if let Some((size, modified)) = current {
            *last = Some((path.to_path_buf(), size, modified, info.clone()));
        }
        Ok(info)
    }
}

pub fn inspect(path: &Path) -> Result<ModelInfo, String> {
    let metadata = std::fs::metadata(path).map_err(|_| "The model file was not found.")?;
    if !metadata.is_file() {
        return Err("The model path is not a file.".into());
    }
    let (header, layout) = File::open(path)
        .map_err(|_| "The model file could not be opened.".to_string())
        .and_then(|file| read_header(BufReader::new(file), metadata.len()))?;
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
        .map_or(0, |time| time.as_nanos());
    Ok(ModelInfo {
        name: file_name.clone(),
        size_mib: metadata.len() / (1024 * 1024),
        fingerprint: crate::util::sha256_hex(
            format!("{file_name}|{architecture}|{}|{modified}", metadata.len()).as_bytes(),
        ),
        architecture,
        layout,
    })
}

/// Returns the string values and what the list of tensors says about memory.
fn read_header(mut reader: impl Read + Seek, file_size: u64) -> Result<(HashMap<String, String>, Layout), String> {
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
    let tensors = u64(&mut reader).map_err(damaged)?;
    let keys = u64(&mut reader).map_err(damaged)?;
    if keys > MAX_KEYS || tensors > MAX_TENSORS {
        return Err("The model file is damaged or incomplete.".into());
    }
    let mut values = HashMap::new();
    let mut layout = Layout::default();
    let mut numbers = HashMap::new();
    for _ in 0..keys {
        let key = string(&mut reader).map_err(damaged)?;
        let kind = u32(&mut reader).map_err(damaged)?;
        if kind == 8 {
            values.insert(key, string(&mut reader).map_err(damaged)?);
        } else if kind == 4 {
            let value = u32(&mut reader).map_err(damaged)?;
            // Without the name of the architecture before it.
            if let Some((_, name)) = key.split_once('.') {
                numbers.insert(name.to_string(), u64::from(value));
            }
        } else {
            skip(&mut reader, kind, 0).map_err(damaged)?;
        }
    }
    let number = |name: &str| numbers.get(name).copied().unwrap_or(0);
    layout.layers = number("block_count") as u32;
    layout.kv_bytes_per_token = kv_bytes_per_token(number);
    layout.state_mib = state_mib(number);
    read_tensors(&mut reader, tensors, file_size, &mut layout).map_err(damaged)?;
    Ok((values, layout))
}

/// Keys and values of all attention layers with 16 bits each, or 0 if the file does not tell.
/// Models with a sliding window need less, never more.
fn kv_bytes_per_token(number: impl Fn(&str) -> u64) -> u64 {
    let heads = number("attention.head_count");
    let heads_kv = match number("attention.head_count_kv") {
        0 => heads,
        count => count,
    };
    let size = |name| match number(name) {
        0 => number("embedding_length").checked_div(heads).unwrap_or(0),
        length => length,
    };
    let layers = number("block_count") / number("full_attention_interval").max(1);
    let total = [layers, heads_kv, size("attention.key_length") + size("attention.value_length"), 2];
    // Damaged numbers must not lead to an overflow.
    total.into_iter().try_fold(1u64, u64::checked_mul).filter(|bytes| *bytes < 1 << 30).unwrap_or(0)
}

/// The state of the layers between those with attention, 32 bits for each number, or 0 if the file
/// does not tell. llama.cpp calls it "RS".
fn state_mib(number: impl Fn(&str) -> u64) -> u64 {
    let Some(attention) = number("block_count").checked_div(number("full_attention_interval")) else { return 0 };
    let (inner, state) = (number("ssm.inner_size"), number("ssm.state_size"));
    let size = inner.checked_mul(state);
    // A short convolution over the values and both kinds of keys.
    let width = inner.saturating_add(number("ssm.group_count").saturating_mul(state).saturating_mul(2));
    let short = number("ssm.conv_kernel").saturating_sub(1).checked_mul(width);
    let total = size.zip(short).and_then(|(size, short)| size.checked_add(short)).filter(|size| *size > 0);
    let bytes = total.and_then(|size| size.checked_mul(4 * (number("block_count") - attention)));
    bytes.filter(|bytes| *bytes < 1 << 32).unwrap_or(0) / (1024 * 1024)
}

/// The size of a tensor is the distance to the next one.
fn read_tensors(reader: &mut (impl Read + Seek), count: u64, file_size: u64, layout: &mut Layout) -> io::Result<()> {
    let mut offsets = Vec::new();
    let (mut embedding, mut ram_only, mut output) = (None, None, false);
    for _ in 0..count {
        let name = string(reader)?;
        let dimensions = u32(reader)?;
        if dimensions > 8 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        for _ in 0..dimensions {
            u64(reader)?;
        }
        let _kind = u32(reader)?;
        let offset = u64(reader)?;
        offsets.push(offset);
        match name.as_str() {
            "token_embd.weight" => embedding = Some(offset),
            "per_layer_token_embd.weight" => ram_only = Some(offset),
            "output.weight" => output = true,
            _ => {}
        }
    }
    offsets.push(file_size.saturating_sub(reader.stream_position()?));
    offsets.sort_unstable();
    let size = |offset: Option<u64>| {
        let next = offset.and_then(|offset| offsets.iter().find(|other| **other > offset).map(|next| next - offset));
        next.unwrap_or(0).div_ceil(1024 * 1024)
    };
    layout.embedding_mib = size(embedding);
    layout.ram_only_mib = size(ram_only);
    layout.tied = embedding.is_some() && !output;
    Ok(())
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
    data.extend(2u64.to_le_bytes());
    data.extend((entries.len() as u64 + 3).to_le_bytes());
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
    text(&mut data, "test.block_count");
    data.extend(4u32.to_le_bytes());
    data.extend(32u32.to_le_bytes());
    // Two tensors, of which only the list exists. The second one starts after 3 MiB.
    for (name, offset) in [("token_embd.weight", 0u64), ("blk.0.attn_q.weight", 3 << 20)] {
        text(&mut data, name);
        data.extend(2u32.to_le_bytes());
        data.extend([1u64.to_le_bytes(), 1u64.to_le_bytes()].concat());
        data.extend(0u32.to_le_bytes());
        data.extend(offset.to_le_bytes());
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
        let layout = Layout { embedding_mib: 3, tied: true, layers: 32, ..Default::default() };
        assert_eq!(info.layout, layout);
    }

    /// llama.cpp reports 50 MiB for Qwen3.5-4B.
    #[test]
    fn the_state_follows_from_the_header() {
        let model = |layers: u64, inner: u64| {
            move |name: &str| match name {
                "block_count" => layers,
                "full_attention_interval" => 4,
                "ssm.inner_size" => inner,
                "ssm.state_size" => 128,
                "ssm.group_count" => 16,
                "ssm.conv_kernel" => 4,
                _ => 0,
            }
        };
        assert_eq!(state_mib(model(32, 4096)), 50);
        assert_eq!(state_mib(model(24, 2048)), 19, "Qwen3.5-2B and 0.8B");
        assert_eq!(state_mib(|_| 0), 0);
        assert_eq!(state_mib(|_| u64::MAX), 0);
        assert_eq!(state_mib(|name| if name == "block_count" { 32 } else { 0 }), 0);
    }

    #[test]
    fn the_context_memory_follows_from_the_header() {
        let model = |values: &'static [(&str, u64)]| {
            kv_bytes_per_token(|name| values.iter().find(|(key, _)| *key == name).map_or(0, |(_, value)| *value))
        };
        // Qwen3.5-4B: every fourth layer. llama.cpp reports 64 MiB for 2048 tokens.
        let qwen = model(&[
            ("block_count", 32),
            ("full_attention_interval", 4),
            ("attention.head_count", 16),
            ("attention.head_count_kv", 4),
            ("attention.key_length", 256),
            ("attention.value_length", 256),
        ]);
        assert_eq!(qwen * 2048, 64 << 20);
        // Phi-4 mini has no key length in its header.
        let derived = model(&[
            ("block_count", 32),
            ("embedding_length", 3072),
            ("attention.head_count", 24),
            ("attention.head_count_kv", 8),
        ]);
        assert_eq!(derived, 32 * 8 * 256 * 2);
        assert_eq!(model(&[]), 0);
        assert_eq!(model(&[("block_count", u64::MAX), ("attention.head_count", 9), ("embedding_length", 900)]), 0);
    }

    #[test]
    fn an_unchanged_file_is_read_once() {
        let directory = tempfile::tempdir().unwrap();
        let (file, other) = (directory.path().join("a.gguf"), directory.path().join("b.gguf"));
        std::fs::write(&file, sample(&[("general.architecture", "qwen35")])).unwrap();
        std::fs::write(&other, sample(&[("general.architecture", "llama")])).unwrap();
        let inspector = Inspector::default();
        let reads = || inspector.reads.load(std::sync::atomic::Ordering::SeqCst);
        let first = inspector.inspect(&file).unwrap();
        for _ in 0..5 {
            assert_eq!(inspector.inspect(&file).unwrap(), first);
        }
        assert_eq!(reads(), 1);
        assert_eq!(inspector.inspect(&other).unwrap().architecture, "llama");
        assert_eq!(reads(), 2);
        // A replaced file, also with the same size.
        std::fs::write(&other, sample(&[("general.architecture", "gemma")])).unwrap();
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        File::options().write(true).open(&other).unwrap().set_modified(later).unwrap();
        assert_eq!(inspector.inspect(&other).unwrap().architecture, "gemma");
        std::fs::remove_file(&other).unwrap();
        assert!(inspector.inspect(&other).is_err());
        std::fs::write(&other, "damaged").unwrap();
        assert!(inspector.inspect(&other).is_err(), "nothing old is used");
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

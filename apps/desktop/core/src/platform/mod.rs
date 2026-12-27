//! Everything that depends on the operating system.
//!
//! Each platform module provides the same functions. Windows is the supported
//! target of Phase I. The Unix module exists so that the shared logic, the messaging
//! path and the browser integration can be tested on Linux, and as a starting point
//! for macOS.

#[cfg(unix)]
#[path = "unix.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

pub use system::{
    bind_child_lifetime, connect, create_private_dir, install_host_manifest, prepare_background_process,
    remove_host_manifest, spawn_detached, ChildGuard, Listener,
};

use crate::inference::resources::{MemorySample, ResourceMonitor};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use sysinfo::System;
use tokio::io::{AsyncRead, AsyncWrite};

pub trait Stream: AsyncRead + AsyncWrite + Send + Unpin {}
impl<T: AsyncRead + AsyncWrite + Send + Unpin> Stream for T {}

/// The folder for settings, the cache and local communication.
///
/// `ECLIPSE_DATA_DIR` replaces it, so that tests never touch real settings.
pub fn data_dir() -> Option<PathBuf> {
    match std::env::var_os("ECLIPSE_DATA_DIR") {
        Some(directory) if !directory.is_empty() => Some(PathBuf::from(directory)),
        _ => system::default_data_dir(),
    }
}

/// The address of the desktop application for one data folder.
pub fn endpoint(data_dir: &Path) -> String {
    system::endpoint(data_dir)
}

pub struct SystemMonitor {
    system: Mutex<System>,
    gpu: Option<system::GpuMemory>,
}

impl Default for SystemMonitor {
    fn default() -> Self {
        Self { system: Mutex::new(System::new()), gpu: system::GpuMemory::open() }
    }
}

impl ResourceMonitor for SystemMonitor {
    fn sample(&self) -> MemorySample {
        const MIB: u64 = 1024 * 1024;
        let mut system = self.system.lock().unwrap();
        system.refresh_memory();
        let gpu = self.gpu.as_ref().and_then(|gpu| gpu.sample());
        MemorySample {
            ram_total_mib: system.total_memory() / MIB,
            ram_available_mib: system.available_memory() / MIB,
            vram_total_mib: gpu.map(|(total, _)| total / MIB),
            vram_free_mib: gpu.map(|(total, used)| total.saturating_sub(used) / MIB),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_is_measured() {
        let sample = SystemMonitor::default().sample();
        assert!(sample.ram_total_mib > 0);
        assert!(sample.ram_available_mib > 0 && sample.ram_available_mib <= sample.ram_total_mib);
    }

    #[test]
    fn endpoints_differ_between_data_folders() {
        assert_ne!(endpoint(Path::new("/a")), endpoint(Path::new("/b")));
        assert_eq!(endpoint(Path::new("/a")), endpoint(Path::new("/a")));
    }
}

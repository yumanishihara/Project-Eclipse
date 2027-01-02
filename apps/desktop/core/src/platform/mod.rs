//! Everything that depends on the operating system.
//!
//! Each platform module provides the same functions. Windows and macOS are supported. Linux serves the tests of the shared logic, the messaging path and the
//! browser integration.

#[cfg(target_os = "macos")]
mod macos_desktop;
#[cfg(target_os = "macos")]
mod macos_quit;
#[cfg(unix)]
#[path = "unix.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;
#[cfg(windows)]
mod windows_desktop;
#[cfg(windows)]
mod windows_indicator;

#[cfg(windows)]
pub use windows_indicator::{set_dark, show_indicator};

#[cfg(target_os = "macos")]
pub use macos_quit::ask_before_quitting;

/// Tests with real windows run one after the other, because there is only one foreground.
#[cfg(all(test, windows))]
static SCREEN: Mutex<()> = Mutex::new(());

pub use system::{
    bind_child_lifetime, connect, create_private_dir, fast_cores, forget_installer, host_folders, installed_browsers,
    installer_record, prepare_background_process, process_memory, register_host, spawn_detached, unregister_host,
    ChildGuard, Listener,
};

use crate::inference::resources::{MemorySample, ProcessMemory, ResourceMonitor};
use crate::inference::Device;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use sysinfo::System;
use tokio::io::{AsyncRead, AsyncWrite};

/// How much memory a process uses, measured by the operating system.
pub type Measured = Option<ProcessMemory>;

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

/// The programs that started this one, the nearest first.
pub fn ancestors() -> Vec<String> {
    use sysinfo::{get_current_pid, ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
    let mut system = System::new();
    let mut names = Vec::new();
    let Ok(mut pid) = get_current_pid() else { return names };
    for _ in 0..6 {
        let kind = ProcessRefreshKind::nothing().with_exe(UpdateKind::Always);
        system.refresh_processes_specifics(ProcessesToUpdate::Some(&[pid]), true, kind);
        let Some(process) = system.process(pid) else { break };
        // The file name is complete; the name of the process may be shortened.
        let name = process.exe().and_then(Path::file_name).unwrap_or(process.name());
        names.push(name.to_string_lossy().into_owned());
        let Some(parent) = process.parent().filter(|parent| *parent != pid) else { break };
        pid = parent;
    }
    names.drain(..names.len().min(1));
    names
}

/// Free space on the disk with this folder, or `None` if the disk is not known.
pub fn free_disk_space(folder: &Path) -> Option<u64> {
    // Windows would otherwise add a prefix that the list of disks does not have.
    let folder = std::path::absolute(folder).ok()?;
    let disks = sysinfo::Disks::new_with_refreshed_list_specifics(sysinfo::DiskRefreshKind::nothing().with_storage());
    let holding = disks.iter().filter(|disk| folder.starts_with(disk.mount_point()));
    let nearest = holding.max_by_key(|disk| disk.mount_point().components().count())?;
    // Some file systems do not report it.
    (nearest.total_space() > 0).then(|| nearest.available_space())
}

/// The address of the desktop application for one data folder.
pub fn endpoint(data_dir: &Path) -> String {
    system::endpoint(data_dir)
}

/// Access to the foreground window, if this system is supported.
pub fn desktop() -> Option<std::sync::Arc<dyn crate::activity::Desktop>> {
    #[cfg(windows)]
    return Some(std::sync::Arc::new(windows_desktop::WindowsDesktop::new()));
    #[cfg(target_os = "macos")]
    return Some(std::sync::Arc::new(macos_desktop::MacDesktop::new()));
    #[cfg(not(any(windows, target_os = "macos")))]
    None
}

/// An application that the user can choose for the blocklist.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledApp {
    pub name: String,
    /// As the rules know it.
    pub program: String,
}

/// Installed applications by name. Without browsers, system programs and others that are never
/// restricted. Reads names from the system only when the user opens the list.
pub fn installed_apps() -> Vec<InstalledApp> {
    let mut apps: Vec<InstalledApp> = system::installed_programs()
        .into_iter()
        .filter_map(|(name, program)| {
            let program = crate::activity::normalize_app(&program).ok()?;
            let ordinary = crate::activity::app_kind(&program) == crate::activity::AppKind::Ordinary;
            let name = crate::util::clean_text(&name, 80);
            (ordinary && !name.is_empty()).then_some(InstalledApp { name, program })
        })
        .collect();
    apps.sort_by_key(|app| (app.name.to_lowercase(), app.program.clone()));
    // The same program under several names, or several entries for one.
    let mut seen = std::collections::HashSet::new();
    apps.retain(|app| seen.insert(app.program.clone()));
    apps
}

/// Whether the application in front covers its whole screen, such as a film or a presentation.
pub fn fullscreen() -> bool {
    #[cfg(windows)]
    return windows_desktop::fullscreen();
    // On macOS such applications have a space of their own, without the windows of others.
    #[cfg(not(windows))]
    false
}

/// Lets the system ask the user for the permission to read window titles, where one exists.
pub fn ask_for_title_access() {
    #[cfg(target_os = "macos")]
    macos_desktop::accessibility(true);
}

/// Keeps timers running while no window is open, where the system would slow them down.
pub fn stay_responsive() {
    #[cfg(target_os = "macos")]
    macos_desktop::stay_responsive();
}

pub struct SystemMonitor {
    system: Mutex<System>,
    /// Opened for the GPU in use and kept until another one is asked for.
    gpu: Mutex<Option<(String, Option<system::GpuMemory>)>>,
}

impl Default for SystemMonitor {
    fn default() -> Self {
        Self { system: Mutex::new(System::new()), gpu: Mutex::new(None) }
    }
}

impl ResourceMonitor for SystemMonitor {
    fn sample(&self, gpu: Option<&Device>) -> MemorySample {
        const MIB: u64 = 1024 * 1024;
        let gpu = {
            let mut open = self.gpu.lock().unwrap();
            // The memory of an integrated GPU is the RAM that is measured anyway.
            match gpu.filter(|device| !device.is_integrated()) {
                None => *open = None,
                Some(device) if open.as_ref().is_some_and(|(name, _)| *name == device.name) => {}
                Some(device) => *open = Some((device.name.clone(), system::GpuMemory::open(&device.name))),
            }
            open.as_ref().and_then(|(_, memory)| memory.as_ref()?.sample())
        };
        let mut system = self.system.lock().unwrap();
        system.refresh_memory();
        // What the system itself says counts more than a calculation that fits every system.
        let own = system::available_memory();
        MemorySample {
            ram_total_mib: system.total_memory() / MIB,
            ram_available_mib: own.unwrap_or_else(|| system.available_memory()) / MIB,
            pressure: system::memory_pressure(),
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
        let sample = SystemMonitor::default().sample(None);
        assert!(sample.ram_total_mib > 0);
        assert!(sample.ram_available_mib > 0 && sample.ram_available_mib <= sample.ram_total_mib);
        assert_eq!(sample.pressure.is_some(), cfg!(target_os = "macos"));
        println!("{sample:?}, fast cores: {:?}", fast_cores());
    }

    #[test]
    fn the_memory_of_a_process_is_measured() {
        let memory = process_memory(std::process::id()).expect("supported on every target");
        assert!(memory.current_mib > 0 && memory.peak_mib >= memory.current_mib);
    }

    #[test]
    fn the_programs_that_started_this_one_are_known() {
        let names = ancestors();
        assert!(!names.is_empty() && names.iter().all(|name| !name.is_empty()), "{names:?}");
    }

    #[test]
    fn the_free_space_is_known() {
        let free = free_disk_space(&std::env::temp_dir());
        assert!(free.is_none_or(|free| free > 0), "{free:?}");
        println!("free: {free:?}");
    }

    #[test]
    fn installed_applications_have_names_that_rules_understand() {
        let apps = installed_apps();
        println!("{} applications, {:?}", apps.len(), apps.iter().take(5).collect::<Vec<_>>());
        for app in &apps {
            assert_eq!(crate::activity::normalize_app(&app.program).as_deref(), Ok(app.program.as_str()));
            assert_eq!(crate::activity::app_kind(&app.program), crate::activity::AppKind::Ordinary, "{app:?}");
        }
        assert!(!apps.is_empty() || cfg!(target_os = "linux"));
    }

    #[test]
    fn endpoints_differ_between_data_folders() {
        assert_ne!(endpoint(Path::new("/a")), endpoint(Path::new("/b")));
        assert_eq!(endpoint(Path::new("/a")), endpoint(Path::new("/a")));
    }
}

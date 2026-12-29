//! Linux and macOS.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::net::{UnixListener, UnixStream};
use tokio::process::{Child, Command};

use crate::inference::resources::ProcessMemory;

pub fn default_data_dir() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support/ProjectEclipse"));
    }
    let base = std::env::var_os("XDG_DATA_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".local/share"));
    Some(base.join("ProjectEclipse"))
}

pub fn create_private_dir(directory: &Path) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    fs::set_permissions(directory, fs::Permissions::from_mode(0o700))
}

pub fn endpoint(data_dir: &Path) -> String {
    data_dir.join("eclipse.sock").to_string_lossy().into_owned()
}

/// The folder is private to the user, which protects the socket in it.
pub struct Listener(UnixListener, String);

impl Listener {
    pub fn bind(endpoint: &str) -> io::Result<Self> {
        let path = Path::new(endpoint);
        // A socket left by a crash blocks the address, but a live one must be kept.
        if fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_socket()) {
            if std::os::unix::net::UnixStream::connect(path).is_ok() {
                return Err(io::ErrorKind::AddrInUse.into());
            }
            fs::remove_file(path)?;
        }
        let listener = UnixListener::bind(path)?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        Ok(Self(listener, endpoint.to_string()))
    }

    pub async fn accept(&mut self) -> io::Result<UnixStream> {
        self.0.accept().await.map(|(stream, _)| stream)
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.1);
    }
}

pub async fn connect(endpoint: &str) -> io::Result<UnixStream> {
    UnixStream::connect(endpoint).await
}

pub fn prepare_background_process(command: &mut Command) {
    #[cfg(target_os = "linux")]
    // SAFETY: prctl and nice are async-signal-safe and use no memory of the parent.
    unsafe {
        command.pre_exec(|| {
            libc::prctl(libc::PR_SET_PDEATHSIG, libc::SIGKILL);
            libc::nice(5);
            Ok(())
        });
    }
    #[cfg(not(target_os = "linux"))]
    let _ = command;
}

/// Ends the child when Eclipse ends, even after a crash. Linux does this through
/// `PR_SET_PDEATHSIG`; other systems need a small watching process.
pub struct ChildGuard {
    _watcher: Option<Watcher>,
}

pub fn bind_child_lifetime(child: &Child) -> io::Result<ChildGuard> {
    if cfg!(target_os = "linux") {
        return Ok(ChildGuard { _watcher: None });
    }
    let id = child.id().ok_or(io::ErrorKind::NotFound)?;
    Ok(ChildGuard { _watcher: Some(Watcher::start(id, "llama-server")?) })
}

/// A shell that waits until its input is closed, which the system does when Eclipse ends. It
/// checks the name of the process first, because process numbers are used again.
struct Watcher(std::process::Child);

impl Watcher {
    fn start(id: u32, name: &str) -> io::Result<Self> {
        const SCRIPT: &str = r#"trap '' INT HUP TERM; read -r _
case "$(ps -o comm= -p "$1")" in *"$2"*) kill -9 "$1";; esac"#;
        std::process::Command::new("/bin/sh")
            .args(["-c", SCRIPT, "eclipse-watcher", &id.to_string(), name])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn()
            .map(Self)
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        // Before its input is closed, so that it does nothing.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[cfg(target_os = "linux")]
pub fn process_memory(id: u32) -> super::Measured {
    let status = fs::read_to_string(format!("/proc/{id}/status")).ok()?;
    let value = |name: &str| {
        let line = status.lines().find_map(|line| line.strip_prefix(name))?;
        Some(line.split_whitespace().next()?.parse::<u64>().ok()? / 1024)
    };
    Some(ProcessMemory { current_mib: value("VmRSS:")?, peak_mib: value("VmHWM:")? })
}

/// The "memory footprint" that Activity Monitor shows. With unified memory it includes what
/// the GPU uses for the process.
#[cfg(target_os = "macos")]
pub fn process_memory(id: u32) -> super::Measured {
    const MIB: u64 = 1024 * 1024;
    let mut usage = std::mem::MaybeUninit::<libc::rusage_info_v4>::zeroed();
    // SAFETY: the buffer has the type that belongs to this flavor.
    let result = unsafe { libc::proc_pid_rusage(id as i32, libc::RUSAGE_INFO_V4, usage.as_mut_ptr().cast()) };
    if result != 0 {
        return None;
    }
    // SAFETY: the call succeeded, and all fields are plain numbers.
    let usage = unsafe { usage.assume_init() };
    Some(ProcessMemory {
        current_mib: usage.ri_phys_footprint / MIB,
        peak_mib: usage.ri_lifetime_max_phys_footprint.max(usage.ri_phys_footprint) / MIB,
    })
}

pub fn spawn_detached(program: &Path) -> io::Result<()> {
    std::process::Command::new(program)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .map(|_| ())
}

fn manifest_folders() -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    let browsers: &[&str] = if cfg!(target_os = "macos") {
        &["Library/Application Support/Google/Chrome", "Library/Application Support/Chromium"]
    } else {
        &[".config/google-chrome", ".config/chromium"]
    };
    browsers.iter().map(|browser| home.join(browser)).filter(|folder| folder.is_dir()).collect()
}

pub fn install_host_manifest(name: &str, data_dir: &Path, json: &[u8]) -> io::Result<PathBuf> {
    let file = format!("{name}.json");
    let own = data_dir.join(&file);
    crate::store::write_atomic(&own, json)?;
    for folder in manifest_folders() {
        let hosts = folder.join("NativeMessagingHosts");
        fs::create_dir_all(&hosts)?;
        crate::store::write_atomic(&hosts.join(&file), json)?;
    }
    Ok(own)
}

pub fn remove_host_manifest(name: &str, data_dir: &Path) -> io::Result<()> {
    let file = format!("{name}.json");
    let _ = fs::remove_file(data_dir.join(&file));
    for folder in manifest_folders() {
        let _ = fs::remove_file(folder.join("NativeMessagingHosts").join(&file));
    }
    Ok(())
}

/// Dedicated GPU memory is not measured here; only RAM is watched. On Apple computers the
/// GPU uses the same memory.
pub struct GpuMemory;

impl GpuMemory {
    pub fn open(_: &str) -> Option<Self> {
        None
    }
    pub fn sample(&self) -> Option<(u64, u64)> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// The way macOS cleans up, tested on every Unix system.
    #[test]
    fn the_watcher_ends_the_child_only_if_eclipse_disappears() {
        let start = || std::process::Command::new("sleep").arg("30").spawn().unwrap();
        let ends = |child: &mut std::process::Child, limit: u64| {
            let begin = Instant::now();
            while begin.elapsed() < Duration::from_millis(limit) {
                if child.try_wait().unwrap().is_some() {
                    return true;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            false
        };
        // Closing its input is what the system does when Eclipse ends in any way.
        let mut child = start();
        let mut watcher = Watcher::start(child.id(), "sleep").unwrap();
        drop(watcher.0.stdin.take());
        assert!(ends(&mut child, 5000));

        let mut child = start();
        drop(Watcher::start(child.id(), "sleep").unwrap());
        assert!(!ends(&mut child, 300), "a normal end leaves the child to its owner");

        // Another program that got the same number must not be touched.
        let mut watcher = Watcher::start(child.id(), "llama-server").unwrap();
        drop(watcher.0.stdin.take());
        assert!(!ends(&mut child, 300));
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

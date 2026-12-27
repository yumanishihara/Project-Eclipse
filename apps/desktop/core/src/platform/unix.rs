//! Linux and macOS.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::net::{UnixListener, UnixStream};
use tokio::process::{Child, Command};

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

/// Linux already ends the child through `PR_SET_PDEATHSIG`.
pub struct ChildGuard;

pub fn bind_child_lifetime(_: &Child) -> ChildGuard {
    ChildGuard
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

/// Dedicated GPU memory is not measured here; only RAM is watched.
pub struct GpuMemory;

impl GpuMemory {
    pub fn open() -> Option<Self> {
        None
    }
    pub fn sample(&self) -> Option<(u64, u64)> {
        None
    }
}

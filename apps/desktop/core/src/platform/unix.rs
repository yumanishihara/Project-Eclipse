//! Linux and macOS.

use std::fs;
use std::io;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::net::{UnixListener, UnixStream};
use tokio::process::{Child, Command};

use crate::browsers::{Browser, Family, BROWSERS};
use crate::inference::resources::{Pressure, ProcessMemory};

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
    // SAFETY: plain numbers. If it fails, the process only keeps its ordinary priority.
    unsafe { libc::setpriority(libc::PRIO_PROCESS, id, 5) };
    Ok(ChildGuard { _watcher: Some(Watcher::start(id, "llama-server")?) })
}

/// A shell that waits until its input is closed, which the system does when Eclipse ends. It
/// checks the name of the process first, because process numbers are used again. `ucomm` is the
/// name without the path, which `ps` would cut off.
struct Watcher(std::process::Child);

impl Watcher {
    fn start(id: u32, name: &str) -> io::Result<Self> {
        const SCRIPT: &str = r#"trap '' INT HUP TERM; read -r _
case "$(ps -o ucomm= -p "$1")" in *"$2"*) kill -9 "$1";; esac"#;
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

/// RAM that programs can get: free memory, and copies of files and data that macOS may drop.
/// Activity Monitor calculates "Memory Used" the same way. While macOS reports no shortage, half of
/// the memory that programs have not used for a while counts too, because macOS compresses it as
/// soon as others need room. Otherwise a Mac with 8 GB and an open browser would hardly ever have
/// room for a model. The general calculation would count all of it and, on a Mac that compresses
/// memory, subtract that again and more.
#[cfg(target_os = "macos")]
pub fn available_memory() -> Option<u64> {
    static HOST: std::sync::OnceLock<libc::mach_port_t> = std::sync::OnceLock::new();
    // SAFETY: no arguments. Each call would add a reference, so there is only one.
    #[allow(deprecated)] // Only in favor of another crate.
    let host = *HOST.get_or_init(|| unsafe { libc::mach_host_self() });
    let mut memory = std::mem::MaybeUninit::<libc::vm_statistics64>::zeroed();
    let mut size = libc::HOST_VM_INFO64_COUNT;
    // SAFETY: the buffer and its size belong to this flavor.
    let result = unsafe { libc::host_statistics64(host, libc::HOST_VM_INFO64, memory.as_mut_ptr().cast(), &mut size) };
    if result != libc::KERN_SUCCESS {
        return None;
    }
    // SAFETY: the call succeeded, and all fields are plain numbers.
    let memory = unsafe { memory.assume_init() };
    // "Free" contains pages that were read ahead from files.
    let free = memory.free_count.saturating_sub(memory.speculative_count);
    let files = u64::from(memory.external_page_count);
    let mut pages = u64::from(free) + files + u64::from(memory.purgeable_count);
    if memory_pressure() == Some(Pressure::Normal) {
        // Inactive memory also contains copies of files, which are counted above.
        pages += u64::from(memory.inactive_count).saturating_sub(files) / 2;
    }
    // SAFETY: no pointers.
    let page = u64::try_from(unsafe { libc::sysconf(libc::_SC_PAGESIZE) }).ok()?;
    Some(pages * page)
}

#[cfg(target_os = "macos")]
fn system_number(name: &std::ffi::CStr) -> Option<i32> {
    let (mut value, mut size) = (0i32, std::mem::size_of::<i32>());
    // SAFETY: the system writes at most `size` bytes into `value`.
    let result = unsafe {
        libc::sysctlbyname(name.as_ptr(), (&mut value as *mut i32).cast(), &mut size, std::ptr::null_mut(), 0)
    };
    (result == 0 && size == std::mem::size_of::<i32>()).then_some(value)
}

/// What Activity Monitor shows in green, yellow and red.
#[cfg(target_os = "macos")]
pub fn memory_pressure() -> Option<Pressure> {
    match system_number(c"kern.memorystatus_vm_pressure_level")? {
        1 => Some(Pressure::Normal),
        2 => Some(Pressure::Warning),
        4 => Some(Pressure::Critical),
        _ => None,
    }
}

/// The performance cores of a Mac. Calculating on the others too makes all of them wait.
#[cfg(target_os = "macos")]
pub fn fast_cores() -> Option<u32> {
    u32::try_from(system_number(c"hw.perflevel0.physicalcpu")?).ok().filter(|count| *count > 0)
}

#[cfg(not(target_os = "macos"))]
pub fn available_memory() -> Option<u64> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn memory_pressure() -> Option<Pressure> {
    None
}

#[cfg(not(target_os = "macos"))]
pub fn fast_cores() -> Option<u32> {
    None
}

/// The bundle that a program of macOS is in.
fn bundle_of(program: &Path) -> Option<&Path> {
    let bundle = program.parent()?.parent()?.parent()?;
    (program.parent()?.ends_with("Contents/MacOS") && bundle.extension()? == "app").then_some(bundle)
}

pub fn spawn_detached(program: &Path) -> io::Result<()> {
    // Started directly, Eclipse would belong to the browser: macOS would ask about permissions in
    // its name and could end both together.
    let mut command = match bundle_of(program).filter(|_| cfg!(target_os = "macos")) {
        Some(bundle) => {
            let mut command = std::process::Command::new("/usr/bin/open");
            command.arg(bundle);
            command
        }
        None => std::process::Command::new(program),
    };
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn().map(|_| ())
}

fn manifest_folders(browser: &Browser) -> Vec<PathBuf> {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else { return Vec::new() };
    let (base, folders) = if cfg!(target_os = "macos") {
        (home.join("Library/Application Support"), browser.mac_folders)
    } else {
        (home, browser.linux_folders)
    };
    folders.iter().map(|folder| base.join(folder)).collect()
}

fn hosts_folder(browser: &Browser, folder: &Path) -> PathBuf {
    let linux_firefox = browser.family == Family::Firefox && cfg!(target_os = "linux");
    folder.join(if linux_firefox { "native-messaging-hosts" } else { "NativeMessagingHosts" })
}

/// Where browsers look for the host. A browser creates its folder when it starts for the first time.
pub fn host_folders() -> Vec<PathBuf> {
    BROWSERS.iter().flat_map(manifest_folders).filter(|folder| folder.is_dir()).collect()
}

/// Tells one browser about the host. Does nothing for a browser that was never used.
pub fn register_host(browser: &Browser, name: &str, _: &Path, json: &[u8]) -> io::Result<()> {
    for folder in manifest_folders(browser).into_iter().filter(|folder| folder.is_dir()) {
        let hosts = hosts_folder(browser, &folder);
        fs::create_dir_all(&hosts)?;
        crate::store::write_atomic(&hosts.join(format!("{name}.json")), json)?;
    }
    Ok(())
}

pub fn unregister_host(browser: &Browser, name: &str) -> io::Result<()> {
    for folder in manifest_folders(browser) {
        let _ = fs::remove_file(hosts_folder(browser, &folder).join(format!("{name}.json")));
    }
    Ok(())
}

/// The name that people see and the file of each application. Only on macOS.
pub fn installed_programs() -> Vec<(String, String)> {
    if !cfg!(target_os = "macos") {
        return Vec::new();
    }
    let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications"));
    let places = [Some(PathBuf::from("/Applications")), Some(PathBuf::from("/System/Applications")), home];
    let entries = |folder: &Path| {
        let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
        entries.map(|entry| entry.path()).filter(|path| path.is_dir()).collect::<Vec<_>>()
    };
    let is_app = |path: &PathBuf| path.extension().is_some_and(|extension| extension == "app");
    let (apps, folders): (Vec<_>, Vec<_>) = places.iter().flatten().flat_map(|place| entries(place)).partition(is_app);
    // Some have a folder of their own, such as the utilities of the system.
    let inside = folders.iter().flat_map(|folder| entries(folder)).filter(is_app);
    apps.into_iter()
        .chain(inside)
        .filter_map(|path| {
            let name = path.file_stem()?.to_string_lossy().into_owned();
            Some((name.clone(), name))
        })
        .collect()
}

pub fn installed_browsers() -> Vec<&'static str> {
    let found = |browser: &&Browser| {
        if cfg!(target_os = "macos") {
            let home = std::env::var_os("HOME").map(|home| PathBuf::from(home).join("Applications"));
            let places = [Some(PathBuf::from("/Applications")), home];
            // The file system of macOS does not distinguish upper and lower case.
            places
                .iter()
                .flatten()
                .any(|place| browser.programs.iter().any(|program| place.join(format!("{program}.app")).is_dir()))
        } else {
            let path = std::env::var_os("PATH").unwrap_or_default();
            std::env::split_paths(&path)
                .any(|folder| browser.programs.iter().any(|program| folder.join(program).is_file()))
        }
    };
    BROWSERS.iter().filter(found).map(|browser| browser.id).collect()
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

/// Only the installer of Windows writes something down.
pub fn installer_record() -> Option<crate::cleanup::Record> {
    None
}

pub fn forget_installer() {}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_program_in_a_bundle_is_recognized() {
        let inside = Path::new("/Applications/Eclipse.app/Contents/MacOS/eclipse-desktop");
        assert_eq!(bundle_of(inside), Some(Path::new("/Applications/Eclipse.app")));
        for other in ["/usr/bin/eclipse-desktop", "/x/Contents/MacOS/eclipse-desktop", "/a.app/eclipse-desktop", "/"] {
            assert_eq!(bundle_of(Path::new(other)), None, "{other}");
        }
    }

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

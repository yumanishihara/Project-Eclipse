//! Windows 11.

use std::ffi::c_void;
use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Mutex;
use std::time::Duration;
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer, ServerOptions};
use tokio::process::{Child, Command};
use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, ERROR_PIPE_BUSY, HANDLE, HLOCAL};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenUser, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
};
use windows::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JobObjectExtendedLimitInformation, SetInformationJobObject,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW, PdhOpenQueryW,
    PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_LARGE, PDH_HCOUNTER, PDH_HQUERY, PDH_MORE_DATA,
};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use winreg::enums::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use winreg::RegKey;

use crate::browsers::{Browser, BROWSERS};
use crate::inference::resources::{same_gpu, Pressure, ProcessMemory};

const BELOW_NORMAL_PRIORITY_CLASS: u32 = 0x0000_4000;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;

/// `%LOCALAPPDATA%\ProjectEclipse`, which other users cannot read.
pub fn default_data_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|base| PathBuf::from(base).join("ProjectEclipse"))
}

/// Folders below the user profile inherit permissions for this user only.
pub fn create_private_dir(directory: &Path) -> io::Result<()> {
    std::fs::create_dir_all(directory)
}

pub fn endpoint(data_dir: &Path) -> String {
    let folder = data_dir.to_string_lossy().to_lowercase();
    format!(r"\\.\pipe\project-eclipse-{}", &crate::util::sha256_hex(folder.as_bytes())[..32])
}

pub struct Listener {
    name: String,
    next: Option<NamedPipeServer>,
}

impl Listener {
    pub fn bind(endpoint: &str) -> io::Result<Self> {
        // `first` fails if another process already owns the name.
        let next = Some(create_pipe(endpoint, true)?);
        Ok(Self { name: endpoint.to_string(), next })
    }

    pub async fn accept(&mut self) -> io::Result<NamedPipeServer> {
        if self.next.is_none() {
            self.next = Some(create_pipe(&self.name, false)?);
        }
        self.next.as_ref().expect("created above").connect().await?;
        let connected = self.next.take().expect("still present");
        // Create the next instance at once, so that the name never disappears.
        self.next = create_pipe(&self.name, false).ok();
        Ok(connected)
    }
}

/// A pipe that only the current user can open, and never from another computer.
fn create_pipe(name: &str, first: bool) -> io::Result<NamedPipeServer> {
    let rules: Vec<u16> = format!("D:P(A;;GA;;;{})", current_user_sid()?).encode_utf16().chain([0]).collect();
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: `rules` is terminated, and the descriptor is freed after its last use.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(rules.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let pipe = ServerOptions::new()
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .create_with_security_attributes_raw(name, (&raw mut attributes).cast::<c_void>());
        LocalFree(Some(HLOCAL(descriptor.0)));
        pipe
    }
}

fn current_user_sid() -> io::Result<String> {
    // SAFETY: buffers have the size Windows asked for, and all handles are released.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut size = 0;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut size);
        // u64 elements give the alignment TOKEN_USER needs.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let result = GetTokenInformation(token, TokenUser, Some(buffer.as_mut_ptr().cast()), size, &mut size);
        let _ = CloseHandle(token);
        result?;
        let user = &*buffer.as_ptr().cast::<TOKEN_USER>();
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string().map_err(io::Error::other);
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid
    }
}

pub async fn connect(endpoint: &str) -> io::Result<NamedPipeClient> {
    for _ in 0..20 {
        match ClientOptions::new().open(endpoint) {
            // All instances are in use for a moment while the server creates another one.
            Err(error) if error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) => {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            result => return result,
        }
    }
    Err(io::ErrorKind::TimedOut.into())
}

pub fn prepare_background_process(command: &mut Command) {
    command.creation_flags(CREATE_NO_WINDOW | BELOW_NORMAL_PRIORITY_CLASS);
}

/// A job object that ends the child when Eclipse ends, even after a crash.
pub struct ChildGuard {
    _job: OwnedHandle,
}

pub fn bind_child_lifetime(child: &Child) -> io::Result<ChildGuard> {
    let process = HANDLE(child.raw_handle().ok_or(io::ErrorKind::NotFound)?);
    // SAFETY: the job handle is owned immediately, and the structure matches its class.
    unsafe {
        let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, PCWSTR::null())?.0);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let handle = HANDLE(job.as_raw_handle());
        SetInformationJobObject(
            handle,
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            std::mem::size_of_val(&limits) as u32,
        )?;
        AssignProcessToJobObject(handle, process)?;
        Ok(ChildGuard { _job: job })
    }
}

/// The working set, which Task Manager shows too.
pub fn process_memory(id: u32) -> super::Measured {
    const MIB: usize = 1024 * 1024;
    let mut counters = PROCESS_MEMORY_COUNTERS::default();
    let size = std::mem::size_of_val(&counters) as u32;
    // SAFETY: the handle is owned immediately, and the size belongs to the structure.
    unsafe {
        let process = OwnedHandle::from_raw_handle(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id).ok()?.0);
        GetProcessMemoryInfo(HANDLE(process.as_raw_handle()), &mut counters, size).ok()?;
    }
    Some(ProcessMemory {
        current_mib: (counters.WorkingSetSize / MIB) as u64,
        peak_mib: (counters.PeakWorkingSetSize / MIB) as u64,
    })
}

pub fn spawn_detached(program: &Path) -> io::Result<()> {
    let spawn = |flags| {
        std::process::Command::new(program)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
            .map(|_| ())
    };
    // Chrome may end everything in the host's job, so the application has to leave it.
    spawn(CREATE_NEW_PROCESS_GROUP | CREATE_BREAKAWAY_FROM_JOB).or_else(|_| spawn(CREATE_NEW_PROCESS_GROUP))
}

fn registry_paths(browser: &Browser, name: &str) -> Vec<String> {
    browser.registry.iter().map(|key| format!(r"Software\{key}\NativeMessagingHosts\{name}")).collect()
}

/// Tells one browser about the host. `file` is the manifest in the data folder.
pub fn register_host(browser: &Browser, name: &str, file: &Path, _: &[u8]) -> io::Result<()> {
    for path in registry_paths(browser, name) {
        let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(path)?;
        key.set_value("", &file.as_os_str())?;
    }
    Ok(())
}

pub fn unregister_host(browser: &Browser, name: &str) -> io::Result<()> {
    for path in registry_paths(browser, name) {
        match RegKey::predef(HKEY_CURRENT_USER).delete_subkey(path) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }
    Ok(())
}

/// The registry needs no folder of the browser, so nothing has to be repeated.
pub fn host_folders() -> Vec<PathBuf> {
    Vec::new()
}

/// Windows reports the available memory in the form that is used anyway.
pub fn available_memory() -> Option<u64> {
    None
}

pub fn memory_pressure() -> Option<Pressure> {
    None
}

pub fn fast_cores() -> Option<u32> {
    None
}

/// The programs that registered themselves as browsers in Windows.
pub fn installed_browsers() -> Vec<&'static str> {
    let mut found = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let Ok(clients) = RegKey::predef(root).open_subkey(r"Software\Clients\StartMenuInternet") else { continue };
        for client in clients.enum_keys().flatten() {
            let command = clients.open_subkey(format!(r"{client}\shell\open\command"));
            let Ok(command) = command.and_then(|key| key.get_value::<String, _>("")) else { continue };
            let program = program_in(&command);
            if Path::new(program).is_file() {
                found.extend(crate::browsers::by_program(program));
            }
        }
    }
    BROWSERS
        .iter()
        .filter(|browser| found.iter().any(|other| other.id == browser.id))
        .map(|browser| browser.id)
        .collect()
}

/// The name that people see and the file of each program that registered one of the two ways to
/// start it. Programs from the Microsoft Store are missing here; they can be entered by name.
pub fn installed_programs() -> Vec<(String, String)> {
    const PATHS: &str = r"Software\Microsoft\Windows\CurrentVersion\App Paths";
    const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
    const UNINSTALL_32: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";
    let mut found = Vec::new();
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        for place in [PATHS, UNINSTALL, UNINSTALL_32] {
            let Ok(entries) = RegKey::predef(root).open_subkey(place) else { continue };
            for entry in entries.enum_keys().flatten() {
                let Ok(key) = entries.open_subkey(&entry) else { continue };
                // The icon of an installed program is usually the one in its own file.
                let value = if place == PATHS { "" } else { "DisplayIcon" };
                let Ok(raw) = key.get_value::<String, _>(value) else { continue };
                let file = icon_file(&raw);
                let lower = file.to_lowercase();
                let helper = ["unins", "setup", "install", "update", "maintenance", r"c:\windows\"];
                if !lower.ends_with(".exe") || helper.iter().any(|word| lower.contains(word)) {
                    continue;
                }
                if !Path::new(file).is_file() {
                    continue;
                }
                let name = super::windows_desktop::description(file)
                    .or_else(|| key.get_value::<String, _>("DisplayName").ok())
                    .or_else(|| Some(Path::new(file).file_stem()?.to_string_lossy().into_owned()));
                found.extend(name.map(|name| (name, file.to_string())));
            }
        }
    }
    found
}

/// An icon is a file and possibly a number, such as `"C:\\a.exe",0`.
fn icon_file(raw: &str) -> &str {
    let raw = raw.trim();
    let file = match raw.rsplit_once(',') {
        Some((file, number)) if number.trim().parse::<i32>().is_ok() => file,
        _ => raw,
    };
    file.trim().trim_matches('"')
}

/// The program at the beginning of a command line.
fn program_in(command: &str) -> &str {
    match command.trim().strip_prefix('"') {
        Some(rest) => rest.split('"').next().unwrap_or_default(),
        None => command.trim(),
    }
}

/// System-wide use of dedicated memory on the GPU that runs the model. The performance
/// counter is the one Task Manager shows and works for every vendor.
///
/// llama.cpp tells the name of a GPU but no identifier that Windows knows. Two GPUs with the
/// same name cannot be told apart, so the one with less free memory counts.
pub struct GpuMemory {
    counter: Mutex<Counter>,
    /// Counter instances start with the identifier of their adapter. Total bytes for each.
    adapters: Vec<(String, u64)>,
}

struct Counter {
    query: PDH_HQUERY,
    counter: PDH_HCOUNTER,
}

// SAFETY: PDH handles may be used from any thread; the mutex prevents parallel use.
unsafe impl Send for Counter {}

impl Drop for Counter {
    fn drop(&mut self) {
        // SAFETY: the query was opened in `GpuMemory::open` and is closed once.
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl GpuMemory {
    /// `None` if Windows does not know a GPU with this name and with memory of its own. Its
    /// memory is then not watched, which is better than watching another GPU.
    pub fn open(name: &str) -> Option<Self> {
        // SAFETY: plain COM and PDH calls with valid output pointers.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
            let adapters: Vec<(String, u64)> = (0..)
                .map_while(|index| factory.EnumAdapters1(index).ok())
                .filter_map(|adapter| adapter.GetDesc1().ok())
                // Integrated GPUs reserve little memory; RAM is what matters for them.
                .filter(|adapter| adapter.DedicatedVideoMemory >= 1 << 30)
                .filter(|adapter| {
                    let text = String::from_utf16_lossy(&adapter.Description);
                    same_gpu(text.trim_end_matches('\0'), name)
                })
                .map(|adapter| {
                    let id = adapter.AdapterLuid;
                    let instance = format!("luid_0x{:08x}_0x{:08x}_", id.HighPart, id.LowPart);
                    (instance, adapter.DedicatedVideoMemory as u64)
                })
                .collect();
            if adapters.is_empty() {
                return None;
            }
            let mut query = PDH_HQUERY::default();
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut holder = Counter { query, counter: PDH_HCOUNTER::default() };
            let path = w!("\\GPU Adapter Memory(*)\\Dedicated Usage");
            if PdhAddEnglishCounterW(holder.query, path, 0, &mut holder.counter) != 0 {
                return None;
            }
            Some(Self { counter: Mutex::new(holder), adapters })
        }
    }

    /// Total and used bytes.
    pub fn sample(&self) -> Option<(u64, u64)> {
        let holder = self.counter.lock().ok()?;
        // SAFETY: the buffer has the size and alignment PDH asked for, and the names
        // in it are read before it is freed.
        unsafe {
            if PdhCollectQueryData(holder.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            let first = PdhGetFormattedCounterArrayW(holder.counter, PDH_FMT_LARGE, &mut size, &mut count, None);
            if first != PDH_MORE_DATA {
                return None;
            }
            let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(holder.counter, PDH_FMT_LARGE, &mut size, &mut count, Some(items)) != 0 {
                return None;
            }
            let items: Vec<(String, u64)> = std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter_map(|item| {
                    let name = item.szName.to_string().ok()?.to_lowercase();
                    Some((name, item.FmtValue.Anonymous.largeValue.max(0) as u64))
                })
                .collect();
            let used = |instance: &str| {
                let own: Vec<u64> =
                    items.iter().filter(|(name, _)| name.starts_with(instance)).map(|(_, used)| *used).collect();
                // Without any value, for example after a driver update, the use is unknown.
                (!own.is_empty()).then(|| own.iter().sum::<u64>())
            };
            self.adapters
                .iter()
                .filter_map(|(instance, total)| used(instance).map(|used| (*total, used)))
                .min_by_key(|(total, used)| total.saturating_sub(*used))
        }
    }
}

/// What the installer wrote down about itself, see `windows/hooks.nsh`. Windows deletes the entry
/// with Eclipse.
const INSTALLED: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\Eclipse";

pub fn installer_record() -> Option<crate::cleanup::Record> {
    let key = RegKey::predef(HKEY_CURRENT_USER).open_subkey(INSTALLED).ok()?;
    let number = |name| key.get_value::<u32, _>(name).ok().map(u64::from);
    Some(crate::cleanup::Record {
        path: PathBuf::from(key.get_value::<std::ffi::OsString, _>("SetupFile").ok()?),
        bytes: number("SetupFileSize")?,
        modified: number("SetupFileTimeHigh")? << 32 | number("SetupFileTimeLow")?,
    })
}

pub fn forget_installer() {
    use winreg::enums::KEY_SET_VALUE;
    if let Ok(key) = RegKey::predef(HKEY_CURRENT_USER).open_subkey_with_flags(INSTALLED, KEY_SET_VALUE) {
        for name in ["SetupFile", "SetupFileSize", "SetupFileTimeHigh", "SetupFileTimeLow"] {
            let _ = key.delete_value(name);
        }
    }
}

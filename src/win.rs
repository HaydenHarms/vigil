use std::ffi::{c_void, OsStr};
use std::os::windows::ffi::OsStrExt;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    mpsc::Sender,
    Arc,
};
use std::thread::JoinHandle;

use raw_window_handle::RawWindowHandle;
use windows::core::{w, Error, Result, PCWSTR, PWSTR};
use windows::Win32::{
    Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_ITEMS,
        FILETIME, HANDLE, HWND, SYSTEMTIME, WAIT_OBJECT_0,
    },
    Storage::FileSystem::{
        CreateFileW, GetDiskFreeSpaceExW, GetDiskFreeSpaceW, GetDriveTypeW,
        GetLogicalDriveStringsW, GetVolumeInformationW, GetVolumeNameForVolumeMountPointW,
        FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    },
    System::{
        Console::{AttachConsole, ATTACH_PARENT_PROCESS},
        ProcessStatus::{GetPerformanceInfo, PERFORMANCE_INFORMATION},
        Registry::*,
        SystemInformation::GetSystemTimeAsFileTime,
        Threading::*,
        Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
        IO::DeviceIoControl,
    },
    UI::{
        Shell::{IsUserAnAdmin, ShellExecuteW},
        WindowsAndMessaging::*,
    },
};

use crate::sampler::Request;

struct Handle(HANDLE);

// The kernel owns the handle. Win32 permits waiting and signaling from different threads.
unsafe impl Send for Handle {}
unsafe impl Sync for Handle {}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: This object owns one live kernel handle.
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

pub struct Instance {
    _mutex: Handle,
    event: Arc<Handle>,
}

pub fn single_instance() -> Result<Option<Instance>> {
    // SAFETY: Both names are static, terminated UTF-16 strings.
    unsafe {
        let event = Arc::new(Handle(CreateEventW(
            None,
            false,
            false,
            w!("Local\\Vigil.Show"),
        )?));
        let mutex = Handle(CreateMutexW(None, false, w!("Local\\Vigil.Instance"))?);
        let already_running = GetLastError() == ERROR_ALREADY_EXISTS;
        if already_running {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            SetEvent(event.0)?;
            Ok(None)
        } else {
            Ok(Some(Instance {
                _mutex: mutex,
                event,
            }))
        }
    }
}

#[derive(Clone)]
pub struct Window {
    hwnd: isize,
    state: Arc<WindowState>,
    requests: Sender<Request>,
    ctx: eframe::egui::Context,
}

// Plain atomics, never a lock: `show` runs on the listener thread and must not
// hold anything the UI thread waits for while it talks to Win32.
struct WindowState {
    hidden: AtomicBool,
    sampling: AtomicBool,
    closed: AtomicBool,
    focus: AtomicBool,
}

impl Window {
    pub fn new(
        raw: RawWindowHandle,
        visible: bool,
        requests: Sender<Request>,
        ctx: eframe::egui::Context,
    ) -> Option<Self> {
        let RawWindowHandle::Win32(raw) = raw else {
            return None;
        };
        Some(Self {
            hwnd: raw.hwnd.get(),
            state: Arc::new(WindowState {
                hidden: AtomicBool::new(!visible),
                sampling: AtomicBool::new(visible),
                closed: AtomicBool::new(false),
                focus: AtomicBool::new(false),
            }),
            requests,
            ctx,
        })
    }

    fn hwnd(&self) -> HWND {
        HWND(self.hwnd as *mut _)
    }

    /// Safe from any thread. Only asynchronous Win32 calls here: a synchronous
    /// one (such as SetForegroundWindow) from the listener thread waits on the
    /// UI thread and can freeze the app. Activation happens in `take_focus`.
    pub fn show(&self) {
        if self.state.closed.load(Ordering::Acquire) {
            return;
        }
        // SAFETY: The app stops the listener before the HWND is destroyed.
        unsafe {
            let hwnd = self.hwnd();
            let command = if IsIconic(hwnd).as_bool() {
                SW_RESTORE
            } else {
                SW_SHOW
            };
            let _ = ShowWindowAsync(hwnd, command);
        }
        self.state.hidden.store(false, Ordering::Release);
        self.state.focus.store(true, Ordering::Release);
        if !self.state.sampling.swap(true, Ordering::AcqRel) {
            let _ = self.requests.send(Request::Visible(true));
        }
        self.ctx.request_repaint();
    }

    /// UI thread only: bring the window to the front after `show`.
    pub fn take_focus(&self) {
        if self.state.focus.swap(false, Ordering::AcqRel) {
            // SAFETY: Called on the thread that owns the live window.
            unsafe {
                let _ = SetForegroundWindow(self.hwnd());
            }
        }
    }

    pub fn hide(&self) {
        // SAFETY: Called on the owning UI thread while the window is live.
        unsafe {
            let _ = ShowWindow(self.hwnd(), SW_HIDE);
        }
        self.state.hidden.store(true, Ordering::Release);
        if self.state.sampling.swap(false, Ordering::AcqRel) {
            let _ = self.requests.send(Request::Visible(false));
        }
    }

    pub fn sync_minimized(&self, minimized: Option<bool>) {
        if let Some(minimized) = minimized {
            // A hidden window does not receive frame callbacks.
            if !self.hidden() && self.state.sampling.load(Ordering::Acquire) == minimized {
                self.state.sampling.store(!minimized, Ordering::Release);
                let _ = self.requests.send(Request::Visible(!minimized));
            }
        }
    }

    pub fn hidden(&self) -> bool {
        self.state.hidden.load(Ordering::Acquire)
    }

    fn closed(&self) -> bool {
        self.state.closed.load(Ordering::Acquire)
    }

    pub fn close(&self) {
        self.state.closed.store(true, Ordering::Release);
    }
}

pub struct Listener {
    instance: Instance,
    window: Window,
    worker: Option<JoinHandle<()>>,
}

impl Instance {
    pub fn listen(self, window: Window) -> Listener {
        let event = self.event.clone();
        let target = window.clone();
        let worker = std::thread::spawn(move || loop {
            // SAFETY: The Arc keeps the event alive while this thread waits.
            if unsafe { WaitForSingleObject(event.0, INFINITE) } != WAIT_OBJECT_0 {
                break;
            }
            if target.closed() {
                break;
            }
            target.show();
        });
        Listener {
            instance: self,
            window,
            worker: Some(worker),
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.window.close();
        // SAFETY: The event remains valid until after the worker joins.
        unsafe {
            let _ = SetEvent(self.instance.event.0);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

pub fn attach_console() {
    // SAFETY: This constant requests the console of the parent process.
    unsafe {
        let _ = AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

pub fn process_count() -> usize {
    let mut info = PERFORMANCE_INFORMATION::default();
    // SAFETY: The output points to an initialized struct of the declared size.
    unsafe {
        if GetPerformanceInfo(
            &mut info,
            std::mem::size_of::<PERFORMANCE_INFORMATION>() as u32,
        )
        .is_ok()
        {
            info.ProcessCount as usize
        } else {
            0
        }
    }
}

pub fn filetime() -> u64 {
    // SAFETY: This function returns the timestamp by value.
    let value = unsafe { GetSystemTimeAsFileTime() };
    (u64::from(value.dwHighDateTime) << 32) | u64::from(value.dwLowDateTime)
}

#[derive(Clone, Copy)]
pub enum Hive {
    User,
    Machine,
}

impl Hive {
    fn key(self) -> HKEY {
        match self {
            Self::User => HKEY_CURRENT_USER,
            Self::Machine => HKEY_LOCAL_MACHINE,
        }
    }
}

struct Key(HKEY);

impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: This wrapper owns a key opened or created by Win32.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain(Some(0)).collect()
}

fn open(hive: Hive, path: &str, access: REG_SAM_FLAGS) -> Result<Option<Key>> {
    let path = wide(path);
    let mut key = HKEY::default();
    // SAFETY: The path is terminated, and the output is writable.
    let status = unsafe {
        RegOpenKeyExW(
            hive.key(),
            PCWSTR(path.as_ptr()),
            None,
            access | KEY_WOW64_64KEY,
            &mut key,
        )
    };
    if status == ERROR_FILE_NOT_FOUND {
        return Ok(None);
    }
    status.ok()?;
    Ok(Some(Key(key)))
}

pub fn strings(hive: Hive, path: &str) -> Result<Vec<(String, String)>> {
    let Some(key) = open(hive, path, KEY_QUERY_VALUE)? else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    let mut name = vec![0_u16; 16_384];
    let mut data = vec![0_u8; 65_536];
    for index in 0.. {
        let mut name_len = name.len() as u32;
        let mut data_len = data.len() as u32;
        let mut kind = 0;
        // SAFETY: Both output buffers are writable for the supplied lengths.
        let status = unsafe {
            RegEnumValueW(
                key.0,
                index,
                Some(PWSTR(name.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut kind),
                Some(data.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if status == ERROR_NO_MORE_ITEMS {
            break;
        }
        if status == windows::Win32::Foundation::ERROR_MORE_DATA {
            continue;
        }
        status.ok()?;
        if kind == REG_SZ.0 || kind == REG_EXPAND_SZ.0 {
            let value = data[..data_len as usize]
                .as_chunks::<2>()
                .0
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .take_while(|&word| word != 0)
                .collect::<Vec<_>>();
            entries.push((
                String::from_utf16_lossy(&name[..name_len as usize]),
                String::from_utf16_lossy(&value),
            ));
        }
    }
    Ok(entries)
}

pub fn approval(hive: Hive, path: &str, name: &str) -> Result<Option<[u8; 12]>> {
    let path = wide(path);
    let name = wide(name);
    let mut data = [0_u8; 12];
    let mut len = data.len() as u32;
    // SAFETY: The strings are terminated and the supplied buffer is writable for len bytes.
    let status = unsafe {
        RegGetValueW(
            hive.key(),
            PCWSTR(path.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_BINARY | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut len),
        )
    };
    match status {
        ERROR_FILE_NOT_FOUND => Ok(None),
        _ => {
            status.ok()?;
            Ok((len == 12).then_some(data))
        }
    }
}

fn write(
    hive: Hive,
    path: &str,
    name: &str,
    kind: REG_VALUE_TYPE,
    data: Option<&[u8]>,
) -> Result<()> {
    let name = wide(name);
    let key = if data.is_some() {
        let path = wide(path);
        let mut key = HKEY::default();
        // SAFETY: The path is terminated and the output key is writable.
        unsafe {
            RegCreateKeyExW(
                hive.key(),
                PCWSTR(path.as_ptr()),
                None,
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE | KEY_WOW64_64KEY,
                None,
                &mut key,
                None,
            )
            .ok()?;
        }
        Key(key)
    } else {
        let Some(key) = open(hive, path, KEY_SET_VALUE)? else {
            return Ok(());
        };
        key
    };
    // SAFETY: The key is live, name terminated, and the data slice valid for the call.
    unsafe {
        if let Some(data) = data {
            RegSetValueExW(key.0, PCWSTR(name.as_ptr()), None, kind, Some(data)).ok()
        } else {
            let status = RegDeleteValueW(key.0, PCWSTR(name.as_ptr()));
            if status == ERROR_FILE_NOT_FOUND {
                Ok(())
            } else {
                status.ok()
            }
        }
    }
}

pub fn set_approval(hive: Hive, path: &str, name: &str, data: &[u8; 12]) -> Result<()> {
    write(hive, path, name, REG_BINARY, Some(data))
}

pub const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn executable_argument(suffix: &str) -> std::io::Result<Vec<u8>> {
    let mut value = vec![u16::from(b'"')];
    value.extend(std::env::current_exe()?.as_os_str().encode_wide());
    value.extend(format!("\"{suffix}").encode_utf16());
    value.push(0);
    Ok(value.into_iter().flat_map(u16::to_le_bytes).collect())
}

pub fn autostart(on: bool) -> std::result::Result<(), Box<dyn std::error::Error>> {
    let value = on
        .then(|| executable_argument(" --background"))
        .transpose()?;
    write(Hive::User, RUN, "Vigil", REG_SZ, value.as_deref())?;
    Ok(())
}

pub fn hook(on: bool) -> std::result::Result<(), Box<dyn std::error::Error>> {
    // SAFETY: This Win32 function takes no parameters.
    if !unsafe { IsUserAnAdmin().as_bool() } {
        return Err("The Task Manager hook requires an administrator console.".into());
    }
    const IFEO: &str =
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\taskmgr.exe";
    let value = on.then(|| executable_argument("")).transpose()?;
    if !on {
        let installed = strings(Hive::Machine, IFEO)?
            .into_iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("Debugger"));
        if let Some((_, command)) = installed {
            let expected = format!("\"{}\"", std::env::current_exe()?.display());
            if !command.eq_ignore_ascii_case(&expected) {
                return Err(
                    "The installed Task Manager debugger points to a different executable.".into(),
                );
            }
        }
    } else if strings(Hive::Machine, IFEO)?
        .into_iter()
        .any(|(name, command)| {
            name.eq_ignore_ascii_case("Debugger")
                && std::env::current_exe().is_ok_and(|exe| {
                    !command.eq_ignore_ascii_case(&format!("\"{}\"", exe.display()))
                })
        })
    {
        return Err("A different Task Manager debugger is already registered.".into());
    }
    write(Hive::Machine, IFEO, "Debugger", REG_SZ, value.as_deref()).map_err(Error::into)
}

pub fn boot_caption(uptime: u64) -> String {
    if uptime == 0 {
        return "Waiting for uptime".into();
    }
    let boot = filetime().saturating_sub(uptime.saturating_mul(10_000_000));
    let boot = FILETIME {
        dwLowDateTime: boot as u32,
        dwHighDateTime: (boot >> 32) as u32,
    };
    let mut utc = SYSTEMTIME::default();
    let mut local = SYSTEMTIME::default();
    // SAFETY: All pointers refer to initialized structs. None selects the current time zone.
    let converted = unsafe {
        FileTimeToSystemTime(&boot, &mut utc)
            .and_then(|()| SystemTimeToTzSpecificLocalTime(None, &utc, &mut local))
    };
    if converted.is_err() {
        return "Since Windows started".into();
    }
    let day = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"][usize::from(local.wDayOfWeek)];
    format!("Since {day} {}:{:02}", local.wHour, local.wMinute)
}

pub fn logical_cores() -> usize {
    // SAFETY: This sentinel requests the total across Windows processor groups.
    (unsafe { GetActiveProcessorCount(u16::MAX) } as usize).max(1)
}

#[derive(Clone, Copy)]
pub struct CpuTimes {
    idle: u64,
    total: u64,
}

impl CpuTimes {
    pub fn usage_since(&self, previous: Self) -> f32 {
        let total = self.total.saturating_sub(previous.total);
        let idle = self.idle.saturating_sub(previous.idle);
        total.saturating_sub(idle) as f32 / total.max(1) as f32 * 100.0
    }
}

pub fn cpu_times() -> Option<CpuTimes> {
    let (mut idle, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: Each optional output points to a separate writable FILETIME.
    unsafe {
        GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).ok()?;
    }
    let ticks =
        |time: FILETIME| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
    Some(CpuTimes {
        idle: ticks(idle),
        total: ticks(kernel) + ticks(user),
    })
}

pub fn end_task(target: &crate::sampler::Process) -> std::result::Result<(), String> {
    use crate::sampler::critical;

    if critical(target.pid, &target.name) {
        return Err("Vigil protects this process.".into());
    }
    let (mut created, mut exit, mut kernel, mut user) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    let mut image = vec![0_u16; 32_768];
    let mut len = image.len() as u32;
    let mut protected = windows::core::BOOL::default();
    let describe = |error: Error| format!("Could not end task. {error}");
    // SAFETY: The handle is owned by this scope. All output pointers refer to
    // writable data, and the same handle is checked and used for termination.
    unsafe {
        let handle = Handle(
            OpenProcess(
                PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE,
                false,
                target.pid,
            )
            .map_err(describe)?,
        );
        GetProcessTimes(handle.0, &mut created, &mut exit, &mut kernel, &mut user)
            .map_err(describe)?;
        let seconds = (u64::from(created.dwHighDateTime) << 32 | u64::from(created.dwLowDateTime))
            / 10_000_000;
        if seconds.saturating_sub(11_644_473_600) != target.started {
            return Err("This process has already exited.".into());
        }
        IsProcessCritical(handle.0, &mut protected).map_err(describe)?;
        QueryFullProcessImageNameW(
            handle.0,
            PROCESS_NAME_WIN32,
            PWSTR(image.as_mut_ptr()),
            &mut len,
        )
        .map_err(describe)?;
        let image = String::from_utf16_lossy(&image[..len as usize]);
        let name = image.rsplit('\\').next().unwrap_or(&image);
        if protected.as_bool() || critical(target.pid, name) {
            return Err("Vigil protects this process.".into());
        }
        if !name.eq_ignore_ascii_case(&target.name) {
            return Err("This process has already exited.".into());
        }
        TerminateProcess(handle.0, 1).map_err(describe)
    }
}

/// One row of the kernel's process list.
pub struct RawProcess {
    pub pid: u32,
    pub name: String,
    /// Creation time as a FILETIME (100 ns ticks since 1601).
    pub created: u64,
    /// User + kernel CPU time in 100 ns ticks.
    pub cpu_time: u64,
    /// Private working set in bytes (Task Manager's "Memory" column).
    pub private_ws: u64,
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQuerySystemInformation(class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

const SYSTEM_PROCESS_INFORMATION: u32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;

/// Every process in one system call, without opening any process handles.
/// This is what Task Manager does; sysinfo opens each process and spread the
/// work over every core, which spiked the whole CPU for a moment.
/// `buffer` is reused between calls and grows as needed.
pub fn processes(buffer: &mut Vec<u64>) -> Vec<RawProcess> {
    if buffer.is_empty() {
        buffer.resize(64 * 1024, 0);
    }
    loop {
        let bytes = (buffer.len() * 8).min(u32::MAX as usize) as u32;
        let mut needed = 0_u32;
        // SAFETY: The buffer is writable for `bytes` bytes and 8-byte aligned.
        let status = unsafe {
            NtQuerySystemInformation(
                SYSTEM_PROCESS_INFORMATION,
                buffer.as_mut_ptr().cast(),
                bytes,
                &mut needed,
            )
        };
        if status == STATUS_INFO_LENGTH_MISMATCH {
            let want = (needed as usize).max(bytes as usize * 2) / 8 + 4096;
            buffer.resize(want, 0);
            continue;
        }
        if status < 0 {
            return Vec::new();
        }
        let base = buffer.as_ptr().cast::<u8>();
        let end = bytes as usize;
        let mut out = Vec::with_capacity(512);
        let mut offset = 0_usize;
        loop {
            if offset + 96 > end {
                break;
            }
            // SAFETY: Offsets follow the documented x64 layout of
            // SYSTEM_PROCESS_INFORMATION and stay inside the filled buffer;
            // reads are unaligned-safe. The image name points into the same
            // buffer, which the kernel filled for this call.
            unsafe {
                let at = base.add(offset);
                let read_u64 = |field: usize| at.add(field).cast::<u64>().read_unaligned();
                let next = at.cast::<u32>().read_unaligned() as usize;
                let pid = read_u64(80) as u32;
                let name_len = at.add(56).cast::<u16>().read_unaligned() as usize / 2;
                let name_ptr = read_u64(64) as *const u16;
                let name = if pid == 0 {
                    "System Idle Process".to_owned()
                } else if name_ptr.is_null() || name_len == 0 {
                    "System".to_owned()
                } else {
                    String::from_utf16_lossy(std::slice::from_raw_parts(name_ptr, name_len))
                };
                out.push(RawProcess {
                    pid,
                    name,
                    created: read_u64(32),
                    cpu_time: read_u64(40).wrapping_add(read_u64(48)),
                    private_ws: read_u64(8),
                });
                if next == 0 {
                    break;
                }
                offset += next;
            }
        }
        return out;
    }
}

// ---------------------------------------------------------------------------
// Drives

#[link(name = "kernel32")]
extern "system" {
    fn SetThreadErrorMode(new: u32, old: *mut u32) -> i32;
}

const SEM_FAILCRITICALERRORS: u32 = 0x0001;
const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
const IOCTL_STORAGE_GET_DEVICE_NUMBER: u32 = 0x002D_1080;
const IOCTL_DISK_GET_PARTITION_INFO_EX: u32 = 0x0007_0048;
const STORAGE_DEVICE_PROPERTY: u32 = 0;
const STORAGE_SEEK_PENALTY_PROPERTY: u32 = 7;

fn from_wide(buffer: &[u16]) -> String {
    let end = buffer.iter().position(|&c| c == 0).unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Root paths of every mounted drive letter (`C:\`, `D:\`, ...).
/// This only reads a bitmask from the kernel; it never touches the drives.
pub fn drive_roots() -> Vec<String> {
    let mut buffer = vec![0_u16; 512];
    // SAFETY: The buffer is writable for its whole length.
    let len = unsafe { GetLogicalDriveStringsW(Some(&mut buffer)) } as usize;
    if len == 0 || len > buffer.len() {
        return Vec::new();
    }
    buffer[..len]
        .split(|&c| c == 0)
        .filter(|root| !root.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// Everything Windows reports about one drive. Can block on a slow drive;
/// call it off the UI thread.
pub fn drive(root: &str) -> crate::disks::Drive {
    use crate::disks::{Drive, Kind};
    // SAFETY: Only changes this thread's error mode, so an empty card reader
    // fails quietly instead of popping up "There is no disk in the drive".
    unsafe {
        SetThreadErrorMode(SEM_FAILCRITICALERRORS, std::ptr::null_mut());
    }
    let path = wide(root);
    let path = PCWSTR(path.as_ptr());
    // SAFETY: `path` is a terminated UTF-16 string that outlives every call
    // below, and every out-pointer refers to a live local.
    unsafe {
        let kind = match GetDriveTypeW(path) {
            2 => Kind::Removable,
            3 => Kind::Fixed,
            4 => Kind::Network,
            5 => Kind::Optical,
            6 => Kind::Ram,
            _ => Kind::Unknown,
        };
        let mut label = [0_u16; 261];
        let mut file_system = [0_u16; 261];
        let (mut serial, mut max_name, mut flags) = (0_u32, 0_u32, 0_u32);
        let ready = GetVolumeInformationW(
            path,
            Some(&mut label),
            Some(&mut serial),
            Some(&mut max_name),
            Some(&mut flags),
            Some(&mut file_system),
        )
        .is_ok();
        let (mut available, mut total, mut free) = (0_u64, 0_u64, 0_u64);
        if ready {
            let _ = GetDiskFreeSpaceExW(
                path,
                Some(&mut available),
                Some(&mut total),
                Some(&mut free),
            );
        }
        let (mut sectors, mut bytes) = (0_u32, 0_u32);
        let cluster = (ready
            && GetDiskFreeSpaceW(path, Some(&mut sectors), Some(&mut bytes), None, None).is_ok())
        .then(|| sectors.saturating_mul(bytes))
        .filter(|&size| size > 0);
        let mut guid = [0_u16; 64];
        let volume_id = GetVolumeNameForVolumeMountPointW(path, &mut guid)
            .ok()
            .map(|()| from_wide(&guid));
        let (device, disk_number, partition) = if kind == Kind::Network {
            (None, None, None)
        } else {
            device_details(root)
        };
        Drive {
            root: root.to_owned(),
            kind,
            ready,
            label: from_wide(&label),
            file_system: from_wide(&file_system),
            serial: ready.then_some(serial),
            max_name,
            flags,
            total,
            free,
            available,
            cluster,
            volume_id,
            device,
            disk_number,
            partition,
        }
    }
}

type Details = (
    Option<crate::disks::Device>,
    Option<(u32, u32)>,
    Option<crate::disks::Partition>,
);

/// Hardware details through the volume's device handle. Opening with no
/// access rights needs no admin and doesn't lock the volume.
fn device_details(root: &str) -> Details {
    let name = wide(format!(r"\\.\{}", root.trim_end_matches('\\')));
    // SAFETY: `name` is terminated; the handle is closed by `Handle`'s Drop.
    let handle = match unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    } {
        Ok(handle) => Handle(handle),
        Err(_) => return (None, None, None),
    };
    let ioctl = |code: u32, input: &[u32], output: &mut [u64]| -> Option<usize> {
        let mut returned = 0_u32;
        // SAFETY: Both buffers are live for the call and sized as passed.
        unsafe {
            DeviceIoControl(
                handle.0,
                code,
                (!input.is_empty()).then_some(input.as_ptr().cast()),
                std::mem::size_of_val(input) as u32,
                Some(output.as_mut_ptr().cast()),
                std::mem::size_of_val(output) as u32,
                Some(&mut returned),
                None,
            )
        }
        .ok()
        .map(|()| returned as usize)
    };

    let mut buffer = vec![0_u64; 128];
    let device = ioctl(
        IOCTL_STORAGE_QUERY_PROPERTY,
        &[STORAGE_DEVICE_PROPERTY, 0, 0],
        &mut buffer,
    )
    .filter(|&len| len >= 32)
    .map(|len| {
        // SAFETY: Reinterpreting the filled u64 buffer as bytes.
        let raw = unsafe { std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), len) };
        let u32_at = |at: usize| u32::from_le_bytes(raw[at..at + 4].try_into().unwrap());
        let text = |at: usize| {
            let offset = u32_at(at) as usize;
            if offset == 0 || offset >= raw.len() {
                return String::new();
            }
            let bytes = &raw[offset..];
            let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
            String::from_utf8_lossy(&bytes[..end]).trim().to_owned()
        };
        crate::disks::Device {
            vendor: text(12),
            product: text(16),
            revision: text(20),
            removable_media: raw[10] != 0,
            bus: Some(u32_at(28) as i32),
            solid_state: None,
        }
    });
    let device = device.map(|mut device| {
        let mut penalty = [0_u64; 2];
        device.solid_state = ioctl(
            IOCTL_STORAGE_QUERY_PROPERTY,
            &[STORAGE_SEEK_PENALTY_PROPERTY, 0, 0],
            &mut penalty,
        )
        .filter(|&len| len >= 9)
        // DEVICE_SEEK_PENALTY_DESCRIPTOR.IncursSeekPenalty is the byte at 8.
        .map(|_| penalty[1] & 0xFF == 0);
        device
    });

    let mut number = [0_u64; 2];
    let disk_number = ioctl(IOCTL_STORAGE_GET_DEVICE_NUMBER, &[], &mut number)
        .filter(|&len| len >= 12)
        // STORAGE_DEVICE_NUMBER { DeviceType, DeviceNumber, PartitionNumber }
        .map(|_| ((number[0] >> 32) as u32, number[1] as u32));

    let mut info = [0_u64; 18];
    let partition = ioctl(IOCTL_DISK_GET_PARTITION_INFO_EX, &[], &mut info)
        .filter(|&len| len >= 32)
        // PARTITION_INFORMATION_EX { PartitionStyle, _, StartingOffset, PartitionLength, ... }
        .map(|_| crate::disks::Partition {
            gpt: info[0] as u32 == 1,
            offset: info[1],
            length: info[2],
        });
    (device, disk_number, partition)
}

/// Opens a drive in File Explorer.
pub fn open_in_explorer(root: &str) {
    let path = wide(root);
    // SAFETY: Both strings are terminated and outlive the call.
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(path.as_ptr()),
            None,
            None,
            SW_SHOWNORMAL,
        );
    }
}

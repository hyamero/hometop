//! The Windows process table: a Toolhelp snapshot, each process's times and token, and its
//! command line and folder read from its own memory.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::{MaybeUninit, size_of};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::PathBuf;

use windows_sys::Wdk::System::Threading::{NtQueryInformationProcess, ProcessBasicInformation};
use windows_sys::Win32::Foundation::{
    ERROR_INSUFFICIENT_BUFFER, FILETIME, HANDLE, INVALID_HANDLE_VALUE, NO_ERROR, UNICODE_STRING,
};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::Security::{
    GetLengthSid, GetTokenInformation, TOKEN_QUERY, TOKEN_USER, TokenUser,
};
use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::SystemInformation::IMAGE_FILE_MACHINE_UNKNOWN;
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetProcessTimes, IsWow64Process2, OpenProcess, OpenProcessToken,
    PROCESS_ACCESS_RIGHTS, PROCESS_BASIC_INFORMATION, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_VM_READ, QueryFullProcessImageNameW,
};

use super::windows_parse::{
    Filled, TcpRow, filetime_ms, job_roots, listed_uid, listeners, own_uid, process_name,
    read_growing, split_command_line, uid_of_sid, utf16_path,
};
use super::{Listener, LiveProcesses, ProcInfo, ProcessTable};
use crate::core::platform::is_terminal_name;

/// `MAX_PATH` and its NUL, which nearly every image path fits, in UTF-16 units.
const FIRST_IMAGE_PATH: usize = 261;
/// The longest path `QueryFullProcessImageNameW` can give, in UTF-16 units.
const MAX_IMAGE_PATH: usize = 32_768;
/// A token's `TOKEN_USER` is a SID (at most 68 bytes) after a pointer and flags.
const MAX_TOKEN_USER_BYTES: u32 = 256;
/// How often the TCP table is asked for again when it grew between the size and the read.
const TCP_TABLE_ATTEMPTS: usize = 5;

/// The start of the PEB, up to `ProcessParameters`; the same on x64 and arm64.
#[repr(C)]
#[derive(Clone, Copy)]
struct PebStart {
    _flags_and_ldr: [usize; 4],
    process_parameters: usize,
}

/// `RTL_USER_PROCESS_PARAMETERS` up to `CommandLine`. windows-sys hides `CurrentDirectory` in a
/// reserved block, so the layout is spelled out here.
#[repr(C)]
#[derive(Clone, Copy)]
struct ProcessParameters {
    _lengths_and_flags: [u32; 4],
    _console_and_standard_handles: [usize; 5],
    current_directory: UNICODE_STRING,
    _current_directory_handle: usize,
    _dll_path: UNICODE_STRING,
    _image_path_name: UNICODE_STRING,
    command_line: UNICODE_STRING,
}

#[cfg(target_pointer_width = "64")]
const _: () = assert!(
    std::mem::offset_of!(PebStart, process_parameters) == 0x20
        && std::mem::offset_of!(ProcessParameters, current_directory) == 0x38
        && std::mem::offset_of!(ProcessParameters, command_line) == 0x70
);

fn owned(raw: HANDLE) -> Option<OwnedHandle> {
    // SAFETY: a handle Win32 has just opened for us, closed only by the owner returned.
    (!raw.is_null() && raw != INVALID_HANDLE_VALUE)
        .then(|| unsafe { OwnedHandle::from_raw_handle(raw) })
}

/// `pid` opened for `access`; `None` when it is gone, protected or out of reach.
pub(crate) fn open_process(pid: u32, access: PROCESS_ACCESS_RIGHTS) -> Option<OwnedHandle> {
    // SAFETY: OpenProcess takes no pointers; a null answer is a failure.
    owned(unsafe { OpenProcess(access, 0, pid) })
}

/// Every process in a Toolhelp snapshot.
pub(crate) fn snapshot() -> Vec<PROCESSENTRY32W> {
    // SAFETY: CreateToolhelp32Snapshot takes no pointers; the answer is checked by `owned`.
    let Some(snapshot) = owned(unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) }) else {
        return Vec::new();
    };
    let snapshot = snapshot.as_raw_handle();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut entries = Vec::new();
    // SAFETY: `entry` is a PROCESSENTRY32W with `dwSize` set, as both calls require.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        entries.push(entry);
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    entries
}

/// A snapshot entry's process name, without `.exe`.
pub(crate) fn entry_name(entry: &PROCESSENTRY32W) -> String {
    let file = &entry.szExeFile;
    let end = file
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(file.len());
    process_name(&String::from_utf16_lossy(&file[..end]))
}

fn filetime_ticks(time: &FILETIME) -> u64 {
    u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)
}

/// A process's start time and the CPU it has used, as FILETIME ticks (100 ns).
pub(crate) struct ProcessTimes {
    pub(crate) start: u64,
    pub(crate) cpu: u64,
}

/// The process's times; `None` when they can't be read.
pub(crate) fn process_times(process: HANDLE) -> Option<ProcessTimes> {
    let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
    // SAFETY: four valid FILETIMEs to fill.
    let read =
        unsafe { GetProcessTimes(process, &mut created, &mut exited, &mut kernel, &mut user) };
    (read != 0).then(|| ProcessTimes {
        start: filetime_ticks(&created),
        cpu: filetime_ticks(&kernel) + filetime_ticks(&user),
    })
}

/// When the process started, in epoch ms; 0 when it can't be read.
fn start_ms(process: HANDLE) -> f64 {
    process_times(process).map_or(0.0, |times| filetime_ms(times.start))
}

/// The process's user, as `uid_of_sid` of its token's user SID.
fn user_id(process: HANDLE) -> Option<u32> {
    user_sid(process).map(|sid| uid_of_sid(&sid))
}

/// The bytes of the user SID in the process's token.
pub(crate) fn user_sid(process: HANDLE) -> Option<Vec<u8>> {
    let mut token: HANDLE = std::ptr::null_mut();
    // SAFETY: `token` receives a handle that `owned` then closes.
    if unsafe { OpenProcessToken(process, TOKEN_QUERY, &mut token) } == 0 {
        return None;
    }
    let token = owned(token)?;
    let mut size = 0;
    // SAFETY: a null buffer of length 0 only asks for the size needed.
    unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            std::ptr::null_mut(),
            0,
            &mut size,
        )
    };
    if !(size_of::<TOKEN_USER>() as u32..=MAX_TOKEN_USER_BYTES).contains(&size) {
        return None;
    }
    let mut buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
    // SAFETY: `buffer` holds `size` bytes, aligned for TOKEN_USER.
    let read = unsafe {
        GetTokenInformation(
            token.as_raw_handle(),
            TokenUser,
            buffer.as_mut_ptr().cast(),
            size,
            &mut size,
        )
    };
    if read == 0 {
        return None;
    }
    // SAFETY: Win32 filled `buffer` with a TOKEN_USER whose SID points inside it.
    let sid = unsafe { (*buffer.as_ptr().cast::<TOKEN_USER>()).User.Sid };
    // SAFETY: the SID is valid while `buffer` lives, and is `GetLengthSid` bytes long.
    let bytes = unsafe { std::slice::from_raw_parts(sid.cast::<u8>(), GetLengthSid(sid) as usize) };
    Some(bytes.to_vec())
}

/// Whether the process has the same 64-bit PEB layout as hometop: a 32-bit (WOW64) one doesn't.
fn has_native_peb(process: HANDLE) -> bool {
    let (mut machine, mut native) = (0, 0);
    // SAFETY: two valid machine types to fill.
    let read = unsafe { IsWow64Process2(process, &mut machine, &mut native) } != 0;
    read && machine == IMAGE_FILE_MACHINE_UNKNOWN
}

/// `T` copied out of another process's memory; `None` unless every byte arrived.
///
/// # Safety
/// Any bit pattern must be a valid `T`.
unsafe fn read_remote<T: Copy>(process: HANDLE, address: usize) -> Option<T> {
    let mut value = MaybeUninit::<T>::uninit();
    let mut read = 0;
    // SAFETY: `value` has room for `size_of::<T>()` bytes; the remote address is only read.
    let ok = unsafe {
        ReadProcessMemory(
            process,
            address as *const c_void,
            value.as_mut_ptr().cast(),
            size_of::<T>(),
            &mut read,
        )
    } != 0;
    // SAFETY: every byte was written, and the caller vouches any bytes make a `T`.
    (ok && read == size_of::<T>()).then(|| unsafe { value.assume_init() })
}

/// A UNICODE_STRING's text out of another process; `Length` is a u16 of bytes, which bounds it.
fn read_remote_units(process: HANDLE, string: &UNICODE_STRING) -> Option<Vec<u16>> {
    let mut units = vec![0u16; usize::from(string.Length) / size_of::<u16>()];
    if units.is_empty() {
        return Some(units);
    }
    let bytes = units.len() * size_of::<u16>();
    let mut read = 0;
    // SAFETY: `units` has room for `bytes`; the remote buffer is only read.
    let ok = unsafe {
        ReadProcessMemory(
            process,
            string.Buffer as *const c_void,
            units.as_mut_ptr().cast(),
            bytes,
            &mut read,
        )
    } != 0;
    (ok && read == bytes).then_some(units)
}

/// One of the process's `RTL_USER_PROCESS_PARAMETERS` strings, through its PEB.
fn read_parameter(pid: u32, field: fn(&ProcessParameters) -> UNICODE_STRING) -> Option<Vec<u16>> {
    let process = open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ)?;
    let process = process.as_raw_handle();
    if !has_native_peb(process) {
        return None;
    }
    let mut basic = PROCESS_BASIC_INFORMATION::default();
    // SAFETY: `basic` is the PROCESS_BASIC_INFORMATION this class fills, with its size.
    let status = unsafe {
        NtQueryInformationProcess(
            process,
            ProcessBasicInformation,
            (&raw mut basic).cast(),
            size_of::<PROCESS_BASIC_INFORMATION>() as u32,
            std::ptr::null_mut(),
        )
    };
    if status < 0 {
        return None;
    }
    // SAFETY: both are integers and UNICODE_STRINGs, valid for any bytes.
    let peb: PebStart = unsafe { read_remote(process, basic.PebBaseAddress as usize) }?;
    // SAFETY: as above.
    let parameters: ProcessParameters = unsafe { read_remote(process, peb.process_parameters) }?;
    read_remote_units(process, &field(&parameters))
}

/// The command line in the process's PEB, as it was given.
pub(crate) fn command_line_text(pid: u32) -> Option<String> {
    read_parameter(pid, |parameters| parameters.command_line)
        .map(|units| String::from_utf16_lossy(&units))
}

/// The process's arguments, split from the command line in its PEB.
pub(crate) fn command_line(pid: u32) -> Vec<String> {
    command_line_text(pid)
        .map(|line| split_command_line(&line))
        .unwrap_or_default()
}

/// The process's working folder, from its PEB.
pub(crate) fn current_directory(pid: u32) -> Option<PathBuf> {
    read_parameter(pid, |parameters| parameters.current_directory)
        .filter(|units| !units.is_empty())
        .map(|units| utf16_path(&units))
}

/// The listener table for one address family, as 8-byte-aligned memory holding a
/// `dwNumEntries` count and then the rows (which are 4-byte aligned, so they follow at byte 4); empty when it can't be read.
fn tcp_table(family: u16) -> Vec<u64> {
    let mut buffer = vec![0u64; 64];
    for _ in 0..TCP_TABLE_ATTEMPTS {
        let mut size = (buffer.len() * size_of::<u64>()) as u32;
        // SAFETY: `buffer` holds `size` bytes, which the call updates to the size it needs.
        let status = unsafe {
            GetExtendedTcpTable(
                buffer.as_mut_ptr().cast(),
                &mut size,
                0,
                u32::from(family),
                TCP_TABLE_OWNER_PID_LISTENER,
                0,
            )
        };
        match status {
            NO_ERROR => return buffer,
            ERROR_INSUFFICIENT_BUFFER => {
                buffer = vec![0u64; (size as usize).div_ceil(size_of::<u64>())];
            }
            _ => break,
        }
    }
    Vec::new()
}

/// The rows of a table from `tcp_table`, never more than its memory holds.
///
/// # Safety
/// `table` must be a filled table whose rows are `Row`s.
unsafe fn table_rows<Row>(table: &[u64]) -> &[Row] {
    const COUNT_BYTES: usize = size_of::<u32>();
    let Some(&header) = table.first() else {
        return &[];
    };
    let room = (std::mem::size_of_val(table) - COUNT_BYTES) / size_of::<Row>();
    let count = (header as u32 as usize).min(room);
    // SAFETY: `count` rows fit in `table` after its count, and `table` is aligned for a row.
    unsafe { std::slice::from_raw_parts(table.as_ptr().byte_add(COUNT_BYTES).cast(), count) }
}

fn v4_rows() -> Vec<TcpRow> {
    let table = tcp_table(AF_INET);
    // SAFETY: a table of MIB_TCPROW_OWNER_PID rows.
    unsafe { table_rows::<MIB_TCPROW_OWNER_PID>(&table) }
        .iter()
        .map(|row| TcpRow {
            pid: row.dwOwningPid,
            addr: IpAddr::V4(Ipv4Addr::from(u32::from_be(row.dwLocalAddr))),
            port_be: row.dwLocalPort,
        })
        .collect()
}

fn v6_rows() -> Vec<TcpRow> {
    let table = tcp_table(AF_INET6);
    // SAFETY: a table of MIB_TCP6ROW_OWNER_PID rows.
    unsafe { table_rows::<MIB_TCP6ROW_OWNER_PID>(&table) }
        .iter()
        .map(|row| TcpRow {
            pid: row.dwOwningPid,
            addr: IpAddr::V6(Ipv6Addr::from(row.ucLocalAddr)),
            port_be: row.dwLocalPort,
        })
        .collect()
}

fn tcp_rows() -> Vec<TcpRow> {
    v4_rows().into_iter().chain(v6_rows()).collect()
}

/// This thread's TCP listener rows. A `list` begins a scan that asks every process for its
/// listeners, so the scan's first `listening` reads both tables and the rest reuse them; outside
/// a scan each call reads them afresh.
enum TcpScan {
    NotBegun,
    Unread,
    Read(Vec<TcpRow>),
}

thread_local! {
    static TCP_SCAN: RefCell<TcpScan> = const { RefCell::new(TcpScan::NotBegun) };
}

impl ProcessTable for LiveProcesses {
    /// Every process in the snapshot; one that can't be opened keeps an unknown start and user.
    fn list(&self) -> Vec<ProcInfo> {
        let mut list: Vec<ProcInfo> = snapshot()
            .iter()
            .map(|entry| {
                let pid = entry.th32ProcessID;
                let process = open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION);
                let (start_ms, user) = process.map_or((0.0, None), |process| {
                    let process = process.as_raw_handle();
                    (start_ms(process), user_id(process))
                });
                ProcInfo {
                    pid,
                    ppid: entry.th32ParentProcessID,
                    pgid: pid,
                    uid: listed_uid(user),
                    name: entry_name(entry),
                    start_ms,
                }
            })
            .collect();
        job_roots(&mut list, is_terminal_name);
        TCP_SCAN.set(TcpScan::Unread);
        list
    }

    fn path(&self, pid: u32) -> Option<PathBuf> {
        let process = open_process(pid, PROCESS_QUERY_LIMITED_INFORMATION)?;
        let units = read_growing(FIRST_IMAGE_PATH, MAX_IMAGE_PATH, |units| {
            let mut size = units.len() as u32;
            // SAFETY: `units` holds `size` units, which the call shrinks to what it wrote.
            let read = unsafe {
                QueryFullProcessImageNameW(
                    process.as_raw_handle(),
                    PROCESS_NAME_WIN32,
                    units.as_mut_ptr(),
                    &mut size,
                )
            };
            let too_small = || {
                std::io::Error::last_os_error().raw_os_error()
                    == Some(ERROR_INSUFFICIENT_BUFFER as i32)
            };
            match read {
                0 if too_small() => Filled::TooSmall,
                0 => Filled::Failed,
                _ => Filled::Units(size as usize),
            }
        })?;
        Some(utf16_path(&units))
    }

    fn args(&self, pid: u32) -> Vec<String> {
        command_line(pid)
    }

    fn cwd(&self, pid: u32) -> Option<PathBuf> {
        current_directory(pid)
    }

    fn open_files(&self, _pid: u32) -> Vec<PathBuf> {
        Vec::new()
    }

    fn listening(&self, pid: u32) -> Vec<Listener> {
        TCP_SCAN.with_borrow_mut(|scan| {
            if matches!(scan, TcpScan::Unread) {
                *scan = TcpScan::Read(tcp_rows());
            }
            match scan {
                TcpScan::Read(rows) => listeners(rows, pid),
                _ => listeners(&tcp_rows(), pid),
            }
        })
    }
}

/// This process's pid, its job root and its user, the ids hometop stops processes around.
pub fn own_ids() -> (u32, u32, u32) {
    let pid = std::process::id();
    let pgid = LiveProcesses
        .list()
        .into_iter()
        .find(|proc| proc.pid == pid)
        .map_or(pid, |me| me.pgid);
    // SAFETY: the current-process pseudo-handle needs no closing.
    let uid = own_uid(user_id(unsafe { GetCurrentProcess() }));
    (pid, pgid, uid)
}

pub fn tty_of(_pid: u32) -> Option<String> {
    None
}

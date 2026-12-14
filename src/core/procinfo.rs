use std::collections::HashMap;
use std::ffi::{OsStr, c_char, c_int};
use std::mem::MaybeUninit;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ProcInfo {
    pub pid: u32,
    pub ppid: u32,
    pub pgid: u32,
    pub uid: u32,
    pub name: String,
    /// Epoch ms.
    pub start_ms: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Bind {
    Loopback,
    All,
    Other(String),
}

impl Bind {
    pub fn reach(&self) -> u8 {
        match self {
            Bind::Loopback => 0,
            Bind::Other(_) => 1,
            Bind::All => 2,
        }
    }

    fn of(addr: IpAddr) -> Bind {
        let addr = match addr {
            IpAddr::V6(v6) => v6.to_ipv4_mapped().map_or(addr, IpAddr::V4),
            IpAddr::V4(_) => addr,
        };
        if addr.is_unspecified() {
            Bind::All
        } else if addr.is_loopback() {
            Bind::Loopback
        } else {
            Bind::Other(addr.to_string())
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listener {
    pub port: u16,
    pub bind: Bind,
}

/// A read of the machine's processes. Every call that fails (the pid is gone, or belongs to
/// another user) answers empty or `None`, never an error.
pub trait ProcessTable {
    fn list(&self) -> Vec<ProcInfo>;
    fn path(&self, pid: u32) -> Option<PathBuf>;
    fn args(&self, pid: u32) -> Vec<String>;
    fn cwd(&self, pid: u32) -> Option<PathBuf>;
    fn open_files(&self, pid: u32) -> Vec<PathBuf>;
    /// TCP sockets in LISTEN, one per port (the widest bind wins), sorted by port.
    fn listening(&self, pid: u32) -> Vec<Listener>;
}

pub fn children(list: &[ProcInfo], pid: u32) -> impl Iterator<Item = &ProcInfo> {
    list.iter().filter(move |proc| proc.ppid == pid)
}

pub struct LiveProcesses;

impl ProcessTable for LiveProcesses {
    fn list(&self) -> Vec<ProcInfo> {
        all_pids()
            .into_iter()
            .filter_map(|pid| {
                // SAFETY: `proc_bsdinfo` is plain C integers and characters.
                let info = unsafe { pid_info::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO) }?;
                Some(ProcInfo {
                    pid,
                    ppid: info.pbi_ppid,
                    pgid: info.pbi_pgid,
                    uid: info.pbi_uid,
                    name: String::from_utf8_lossy(&until_nul(&info.pbi_comm)).into_owned(),
                    start_ms: info.pbi_start_tvsec as f64 * 1000.0
                        + (info.pbi_start_tvusec / 1000) as f64,
                })
            })
            .collect()
    }

    fn path(&self, pid: u32) -> Option<PathBuf> {
        let mut buffer = [0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
        // SAFETY: `buffer` has the stated number of writable bytes.
        let len = unsafe {
            libc::proc_pidpath(
                pid as c_int,
                buffer.as_mut_ptr().cast(),
                buffer.len() as u32,
            )
        };
        (len > 0).then(|| path_from(&buffer[..len as usize]))
    }

    fn args(&self, pid: u32) -> Vec<String> {
        procargs(pid).map_or_else(Vec::new, |raw| parse_procargs(&raw))
    }

    fn cwd(&self, pid: u32) -> Option<PathBuf> {
        // SAFETY: `proc_vnodepathinfo` is plain C integers and characters.
        let info =
            unsafe { pid_info::<libc::proc_vnodepathinfo>(pid, libc::PROC_PIDVNODEPATHINFO) }?;
        vnode_path(&info.pvi_cdir)
    }

    fn open_files(&self, pid: u32) -> Vec<PathBuf> {
        fds(pid)
            .into_iter()
            .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_VNODE as u32)
            .filter_map(|fd| fd_path(pid, fd.proc_fd))
            .collect()
    }

    fn listening(&self, pid: u32) -> Vec<Listener> {
        collapse(
            fds(pid)
                .into_iter()
                .filter(|fd| fd.proc_fdtype == libc::PROX_FDTYPE_SOCKET as u32)
                .filter_map(|fd| listener_of(pid, fd.proc_fd)),
        )
    }
}

/// One listener per port with its widest bind, sorted by port; specific addresses that share
/// a port are listed together.
fn collapse(listeners: impl IntoIterator<Item = Listener>) -> Vec<Listener> {
    let mut by_port: HashMap<u16, Bind> = HashMap::new();
    for listener in listeners {
        let widest = by_port.entry(listener.port).or_insert(Bind::Loopback);
        match (&mut *widest, listener.bind) {
            (Bind::Other(known), Bind::Other(address))
                if !known.split(", ").any(|seen| seen == address) =>
            {
                known.push_str(", ");
                known.push_str(&address);
            }
            (widest, bind) if bind.reach() > widest.reach() => *widest = bind,
            _ => {}
        }
    }
    let mut listeners: Vec<Listener> = by_port
        .into_iter()
        .map(|(port, bind)| Listener { port, bind })
        .collect();
    listeners.sort_by_key(|listener| listener.port);
    listeners
}

const PROC_PIDFDVNODEPATHINFO: c_int = 2;

/// `struct vnode_fdinfowithpath` from `<sys/proc_info.h>`: a 24-byte `struct proc_fileinfo`
/// (`u32 fi_openflags, u32 fi_status, off_t fi_offset, i32 fi_type, u32 fi_guardflags`) then
/// `struct vnode_info_path`.
#[repr(C)]
struct VnodeFdInfoWithPath {
    pfi: [u8; 24],
    pvip: libc::vnode_info_path,
}

const PROC_PIDFDSOCKETINFO: c_int = 3;

/// `struct socket_fdinfo` is a 24-byte `proc_fileinfo` then `struct socket_info` (`psi`), whose
/// `soi_kind` sits 232 bytes in and whose `soi_proto` union starts 240 bytes in; for TCP that
/// is `struct tcp_sockinfo` opening with an `in_sockinfo`. libc has no binding for it, so the
/// reads are by byte offset, measured from the macOS 27 SDK and checked by the live tests.
const SOCKET_FDINFO_SIZE: usize = 792;
const SOCKET_KIND_OFFSET: usize = 256;
const LOCAL_PORT_OFFSET: usize = 268;
const IP_VERSION_FLAGS_OFFSET: usize = 288;
const LOCAL_V6_ADDR_OFFSET: usize = 312;
const LOCAL_V4_ADDR_OFFSET: usize = 324;
const TCP_STATE_OFFSET: usize = 344;
const SOCKINFO_TCP: i32 = 2;
const TSI_S_LISTEN: i32 = 1;
const INI_IPV4: u8 = 1;
const INI_IPV6: u8 = 2;

fn all_pids() -> Vec<u32> {
    let mut capacity = 1024;
    loop {
        let mut pids = vec![0 as c_int; capacity];
        let bytes = (capacity * size_of::<c_int>()) as c_int;
        // SAFETY: `pids` has `bytes` writable bytes.
        let count = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        let Ok(count) = usize::try_from(count) else {
            return Vec::new();
        };
        if count < capacity {
            pids.truncate(count);
            return pids.into_iter().map(|pid| pid as u32).collect();
        }
        capacity *= 2;
    }
}

/// The device path of `pid`'s controlling terminal, as `/dev/ttys004`.
pub fn tty_of(pid: u32) -> Option<String> {
    // SAFETY: `proc_bsdinfo` is plain C integers and characters.
    let info = unsafe { pid_info::<libc::proc_bsdinfo>(pid, libc::PROC_PIDTBSDINFO) }?;
    let device = u64::from(info.e_tdev);
    if info.e_tdev == NO_DEVICE {
        return None;
    }
    std::fs::read_dir("/dev")
        .ok()?
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with("tty"))
        .find(|entry| {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(entry.path()).is_ok_and(|meta| meta.rdev() == device)
        })
        .map(|entry| entry.path().to_string_lossy().into_owned())
}

/// `e_tdev` for a process without a controlling terminal: `NODEV`, which is `(dev_t)-1`.
const NO_DEVICE: u32 = u32::MAX;

/// # Safety
/// Any bytes must make a valid `T`.
unsafe fn pid_info<T>(pid: u32, flavor: c_int) -> Option<T> {
    let mut value = MaybeUninit::<T>::zeroed();
    let size = size_of::<T>() as c_int;
    // SAFETY: `value` has `size` writable bytes.
    let written =
        unsafe { libc::proc_pidinfo(pid as c_int, flavor, 0, value.as_mut_ptr().cast(), size) };
    // SAFETY: the kernel wrote all of `T`, and the caller vouches any bytes make a `T`.
    (written == size).then(|| unsafe { value.assume_init() })
}

fn fds(pid: u32) -> Vec<libc::proc_fdinfo> {
    let empty = libc::proc_fdinfo {
        proc_fd: 0,
        proc_fdtype: 0,
    };
    let mut capacity = 64;
    loop {
        let mut fds = vec![empty; capacity];
        let bytes = (capacity * size_of::<libc::proc_fdinfo>()) as c_int;
        // SAFETY: `fds` has `bytes` writable bytes.
        let written = unsafe {
            libc::proc_pidinfo(
                pid as c_int,
                libc::PROC_PIDLISTFDS,
                0,
                fds.as_mut_ptr().cast(),
                bytes,
            )
        };
        if written <= 0 {
            return Vec::new();
        }
        let count = written as usize / size_of::<libc::proc_fdinfo>();
        if count < capacity {
            fds.truncate(count);
            return fds;
        }
        capacity *= 2;
    }
}

fn fd_path(pid: u32, fd: i32) -> Option<PathBuf> {
    let mut info = MaybeUninit::<VnodeFdInfoWithPath>::zeroed();
    let size = size_of::<VnodeFdInfoWithPath>() as c_int;
    // SAFETY: `info` has `size` writable bytes.
    let written = unsafe {
        libc::proc_pidfdinfo(
            pid as c_int,
            fd,
            PROC_PIDFDVNODEPATHINFO,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    // SAFETY: the kernel wrote the whole record, which is plain C integers and characters.
    let info = (written == size).then(|| unsafe { info.assume_init() })?;
    vnode_path(&info.pvip)
}

fn listener_of(pid: u32, fd: i32) -> Option<Listener> {
    let mut info = [0u8; SOCKET_FDINFO_SIZE];
    // SAFETY: `info` has `SOCKET_FDINFO_SIZE` writable bytes.
    let written = unsafe {
        libc::proc_pidfdinfo(
            pid as c_int,
            fd,
            PROC_PIDFDSOCKETINFO,
            info.as_mut_ptr().cast(),
            SOCKET_FDINFO_SIZE as c_int,
        )
    };
    if written != SOCKET_FDINFO_SIZE as c_int {
        return None;
    }
    let int_at = |offset: usize| i32::from_ne_bytes(info[offset..offset + 4].try_into().unwrap());
    if int_at(SOCKET_KIND_OFFSET) != SOCKINFO_TCP || int_at(TCP_STATE_OFFSET) != TSI_S_LISTEN {
        return None;
    }
    let addr = if info[IP_VERSION_FLAGS_OFFSET] & INI_IPV4 != 0 {
        let octets: [u8; 4] = info[LOCAL_V4_ADDR_OFFSET..LOCAL_V4_ADDR_OFFSET + 4]
            .try_into()
            .unwrap();
        Ipv4Addr::from(octets).into()
    } else if info[IP_VERSION_FLAGS_OFFSET] & INI_IPV6 != 0 {
        let octets: [u8; 16] = info[LOCAL_V6_ADDR_OFFSET..LOCAL_V6_ADDR_OFFSET + 16]
            .try_into()
            .unwrap();
        Ipv6Addr::from(octets).into()
    } else {
        return None;
    };
    Some(Listener {
        port: u16::from_be_bytes([info[LOCAL_PORT_OFFSET], info[LOCAL_PORT_OFFSET + 1]]),
        bind: Bind::of(addr),
    })
}

fn procargs(pid: u32) -> Option<Vec<u8>> {
    let mut mib = [libc::CTL_KERN, libc::KERN_PROCARGS2, pid as c_int];
    let mut size = 0;
    // SAFETY: a null buffer asks only for the size, written to `size`.
    let sized = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            ptr::null_mut(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    if sized != 0 || size == 0 {
        return None;
    }
    let mut raw = vec![0u8; size];
    // SAFETY: `raw` has `size` writable bytes, and the kernel lowers `size` to what it wrote.
    let read = unsafe {
        libc::sysctl(
            mib.as_mut_ptr(),
            3,
            raw.as_mut_ptr().cast(),
            &mut size,
            ptr::null_mut(),
            0,
        )
    };
    (read == 0).then(|| {
        raw.truncate(size);
        raw
    })
}

/// `KERN_PROCARGS2` is a native `int argc`, the executable path, NUL padding, then `argc`
/// NUL-terminated arguments (and the environment after them).
fn parse_procargs(raw: &[u8]) -> Vec<String> {
    let Some((argc, rest)) = raw.split_first_chunk::<4>() else {
        return Vec::new();
    };
    let argc = c_int::from_ne_bytes(*argc).max(0) as usize;
    let exec_end = rest
        .iter()
        .position(|&byte| byte == 0)
        .unwrap_or(rest.len());
    let rest = &rest[exec_end..];
    let args_start = rest
        .iter()
        .position(|&byte| byte != 0)
        .unwrap_or(rest.len());
    rest[args_start..]
        .split(|&byte| byte == 0)
        .take(argc)
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect()
}

fn vnode_path(info: &libc::vnode_info_path) -> Option<PathBuf> {
    let path = until_nul(info.vip_path.as_flattened());
    (!path.is_empty()).then(|| path_from(&path))
}

fn until_nul(chars: &[c_char]) -> Vec<u8> {
    chars
        .iter()
        .take_while(|&&byte| byte != 0)
        .map(|&byte| byte as u8)
        .collect()
}

fn path_from(bytes: &[u8]) -> PathBuf {
    PathBuf::from(OsStr::from_bytes(bytes))
}

#[derive(Clone, Debug, Default)]
pub struct FakeProcesses {
    pub procs: Vec<ProcInfo>,
    pub paths: HashMap<u32, PathBuf>,
    pub args: HashMap<u32, Vec<String>>,
    pub cwds: HashMap<u32, PathBuf>,
    pub files: HashMap<u32, Vec<PathBuf>>,
    pub listeners: HashMap<u32, Vec<Listener>>,
}

impl ProcessTable for FakeProcesses {
    fn list(&self) -> Vec<ProcInfo> {
        self.procs.clone()
    }

    fn path(&self, pid: u32) -> Option<PathBuf> {
        self.paths.get(&pid).cloned()
    }

    fn args(&self, pid: u32) -> Vec<String> {
        self.args.get(&pid).cloned().unwrap_or_default()
    }

    fn cwd(&self, pid: u32) -> Option<PathBuf> {
        self.cwds.get(&pid).cloned()
    }

    fn open_files(&self, pid: u32) -> Vec<PathBuf> {
        self.files.get(&pid).cloned().unwrap_or_default()
    }

    fn listening(&self, pid: u32) -> Vec<Listener> {
        self.listeners.get(&pid).cloned().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::{Command, Stdio};
    use std::time::{SystemTime, UNIX_EPOCH};

    fn live() -> Box<dyn ProcessTable + Send> {
        Box::new(LiveProcesses)
    }

    fn own_pid() -> u32 {
        std::process::id()
    }

    fn binary_name() -> String {
        std::env::current_exe()
            .expect("test binary path")
            .file_name()
            .expect("test binary name")
            .to_string_lossy()
            .into_owned()
    }

    fn now_ms() -> f64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock after epoch")
            .as_millis() as f64
    }

    #[test]
    fn the_test_process_lists_itself_with_its_start_time() {
        let procs = live();
        let list = procs.list();
        let me = list
            .iter()
            .find(|proc| proc.pid == own_pid())
            .expect("own pid listed");
        let now = now_ms();
        assert!(
            me.start_ms <= now && me.start_ms > now - 3_600_000.0,
            "start {} not within the hour before {now}",
            me.start_ms
        );
        let path = procs.path(own_pid()).expect("own path");
        assert!(path.ends_with(binary_name()), "{path:?}");
    }

    #[test]
    fn a_spawned_child_is_found_by_its_parent() {
        let mut child = Command::new("sleep")
            .arg("5")
            .stdout(Stdio::null())
            .spawn()
            .expect("spawn sleep");
        let list = live().list();
        let found = children(&list, own_pid()).any(|proc| proc.pid == child.id());
        child.kill().expect("kill sleep");
        child.wait().expect("reap sleep");
        assert!(found, "child {} not listed under {}", child.id(), own_pid());
    }

    #[test]
    fn open_files_include_a_file_this_process_holds() {
        let path = crate::core::test_dir("procinfo-open").join("held.txt");
        let _held = std::fs::File::create(&path).expect("create held file");
        let canonical = path.canonicalize().expect("canonical path");
        let files = live().open_files(own_pid());
        assert!(files.contains(&canonical), "{canonical:?} not in {files:?}");
    }

    #[test]
    fn cwd_and_args_of_this_process() {
        let procs = live();
        assert_eq!(
            procs.cwd(own_pid()),
            Some(std::env::current_dir().expect("cwd"))
        );
        let args = procs.args(own_pid());
        let first = args.first().expect("argv[0]");
        assert!(first.ends_with(&binary_name()), "{args:?}");
    }

    #[test]
    fn the_fd_path_record_matches_the_sdk_layout() {
        let proc_fileinfo = 2 * size_of::<u32>() + size_of::<libc::off_t>() + 2 * size_of::<u32>();
        assert_eq!(proc_fileinfo, 24);
        assert_eq!(std::mem::offset_of!(VnodeFdInfoWithPath, pvip), 24);
        assert_eq!(size_of::<libc::vnode_info_path>(), 1176);
        assert_eq!(size_of::<VnodeFdInfoWithPath>(), 1200);
    }

    #[test]
    fn a_gone_pid_reads_as_nothing() {
        let mut child = Command::new("true").spawn().expect("spawn true");
        let pid = child.id();
        child.wait().expect("reap true");
        let procs = live();
        assert_eq!(procs.path(pid), None);
        assert_eq!(procs.args(pid), Vec::<String>::new());
        assert_eq!(procs.cwd(pid), None);
        assert_eq!(procs.open_files(pid), Vec::<PathBuf>::new());
    }

    #[test]
    fn a_listening_socket_is_found_with_its_port() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let found = live().listening(own_pid());
        assert!(
            found.contains(&Listener {
                port,
                bind: Bind::Loopback
            }),
            "{found:?}"
        );
        drop(listener);
        assert!(!live().listening(own_pid()).iter().any(|l| l.port == port));
    }

    #[test]
    fn ipv4_and_ipv6_on_one_port_collapse() {
        let v6 = std::net::TcpListener::bind("[::]:0").unwrap();
        let port = v6.local_addr().unwrap().port();
        let _v4 = std::net::TcpListener::bind(("127.0.0.1", port)).unwrap();
        let found: Vec<_> = live()
            .listening(own_pid())
            .into_iter()
            .filter(|l| l.port == port)
            .collect();
        assert_eq!(
            found,
            [Listener {
                port,
                bind: Bind::All
            }]
        );
    }

    #[test]
    fn the_list_carries_group_and_user() {
        let me = live()
            .list()
            .into_iter()
            .find(|p| p.pid == own_pid())
            .unwrap();
        assert_eq!(me.uid, unsafe { libc::getuid() });
        assert_eq!(me.pgid, unsafe { libc::getpgrp() } as u32);
    }

    #[test]
    fn a_connected_socket_is_not_listening() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let client = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        let (_accepted, _) = listener.accept().unwrap();
        let ephemeral = client.local_addr().unwrap().port();
        let found = live().listening(own_pid());
        assert_eq!(
            found.iter().filter(|l| l.port == port).count(),
            1,
            "{found:?}"
        );
        assert!(!found.iter().any(|l| l.port == ephemeral), "{found:?}");
    }

    #[test]
    fn an_ipv4_mapped_address_reads_as_its_ipv4_bind() {
        let mapped = |text: &str| Bind::of(text.parse::<Ipv6Addr>().unwrap().into());
        assert_eq!(mapped("::ffff:127.0.0.1"), Bind::Loopback);
        assert_eq!(mapped("::ffff:0.0.0.0"), Bind::All);
        assert_eq!(
            mapped("::ffff:192.168.1.5"),
            Bind::Other("192.168.1.5".into())
        );
    }

    #[test]
    fn two_specific_addresses_on_one_port_are_both_kept() {
        let on = |port, bind| Listener { port, bind };
        let other = |text: &str| Bind::Other(text.into());
        let found = collapse([
            on(80, other("192.168.1.5")),
            on(80, other("10.0.0.2")),
            on(80, other("192.168.1.5")),
            on(80, Bind::Loopback),
            on(22, Bind::Loopback),
        ]);
        assert_eq!(
            found,
            [
                on(22, Bind::Loopback),
                on(80, other("192.168.1.5, 10.0.0.2"))
            ]
        );
        assert_eq!(
            collapse([on(80, other("10.0.0.2")), on(80, Bind::All)]),
            [on(80, Bind::All)]
        );
    }

    #[test]
    fn a_gone_pid_listens_on_nothing() {
        let mut child = Command::new("true").spawn().expect("spawn true");
        let pid = child.id();
        child.wait().expect("reap true");
        assert_eq!(live().listening(pid), Vec::<Listener>::new());
    }
}

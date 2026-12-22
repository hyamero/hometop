use std::collections::HashMap;
use std::net::IpAddr;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
pub(crate) mod linux;
#[cfg(any(target_os = "linux", test))]
pub(crate) mod linux_parse;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(target_os = "macos")]
pub use macos::tty_of;
#[cfg(windows)]
pub(crate) mod windows;
#[cfg(any(windows, test))]
pub(crate) mod windows_parse;
#[cfg(windows)]
pub use windows::{own_ids, tty_of};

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

    pub fn of(addr: IpAddr) -> Bind {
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

/// This process's pid, process group and user id, the ids hometop signals around.
#[cfg(unix)]
pub fn own_ids() -> (u32, u32, u32) {
    // SAFETY: these calls take no arguments and cannot fail.
    unsafe {
        (
            libc::getpid() as u32,
            libc::getpgrp() as u32,
            libc::getuid(),
        )
    }
}

/// One listener per port with its widest bind, sorted by port; specific addresses that share
/// a port are listed together.
pub fn collapse(listeners: impl IntoIterator<Item = Listener>) -> Vec<Listener> {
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
    use std::net::Ipv6Addr;
    use std::process::Command;
    use std::process::Stdio;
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

    /// A child that runs for about five seconds.
    fn sleeper() -> Command {
        if cfg!(windows) {
            let mut ping = Command::new("cmd");
            ping.args(["/c", "ping", "-n", "5", "127.0.0.1"]);
            ping
        } else {
            let mut sleep = Command::new("sleep");
            sleep.arg("5");
            sleep
        }
    }

    /// The pid of a child that has exited and been waited for.
    fn gone_pid() -> u32 {
        let mut child = if cfg!(windows) {
            Command::new("cmd").args(["/c", "exit"]).spawn()
        } else {
            Command::new("true").spawn()
        }
        .expect("spawn a child that exits");
        child.wait().expect("reap the child");
        child.id()
    }

    #[test]
    fn a_spawned_child_is_found_by_its_parent() {
        let mut child = sleeper()
            .stdout(Stdio::null())
            .spawn()
            .expect("spawn sleep");
        let list = live().list();
        let found = children(&list, own_pid()).any(|proc| proc.pid == child.id());
        child.kill().expect("kill sleep");
        child.wait().expect("reap sleep");
        assert!(found, "child {} not listed under {}", child.id(), own_pid());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_child_whose_name_is_not_utf8_is_listed() {
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::process::CommandExt;
        let sleep = crate::core::paths::which_on(&std::env::var("PATH").unwrap(), "sleep")
            .expect("sleep on PATH");
        let link = crate::core::test_dir("procinfo-name")
            .join(std::ffi::OsStr::from_bytes(b"sleepy-\xe6\x97\xa5\xe6\x97"));
        std::os::unix::fs::symlink(sleep, &link).expect("link sleep");
        let mut child = Command::new(&link)
            .arg0("sleep")
            .arg("5")
            .stdout(Stdio::null())
            .spawn()
            .expect("spawn sleep");
        let found = live().list().into_iter().any(|proc| proc.pid == child.id());
        child.kill().expect("kill sleep");
        child.wait().expect("reap sleep");
        assert!(found, "child {} not listed", child.id());
    }

    #[cfg(unix)]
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
    fn a_gone_pid_reads_as_nothing() {
        let pid = gone_pid();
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

    #[cfg(windows)]
    #[test]
    fn windows_reads_the_listeners_once_a_scan() {
        let procs = live();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let listed = || {
            procs
                .listening(own_pid())
                .iter()
                .any(|listener| listener.port == port)
        };
        procs.list();
        assert!(listed());
        drop(listener);
        assert!(listed(), "read again within the scan");
        procs.list();
        assert!(!listed(), "kept past the scan");
    }

    /// Linux's `[::]` socket is dual-stack and already holds the IPv4 port, so this pair can't
    /// be bound there.
    #[cfg(target_os = "macos")]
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

    #[cfg(unix)]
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
    fn own_ids_match_this_process_in_the_list() {
        let (pid, pgid, uid) = own_ids();
        assert_eq!(pid, own_pid());
        let me = live()
            .list()
            .into_iter()
            .find(|proc| proc.pid == pid)
            .expect("own pid listed");
        assert_eq!((me.pgid, me.uid), (pgid, uid));
    }

    #[cfg(windows)]
    #[test]
    fn windows_lists_this_process_under_its_parent_with_its_exact_path() {
        let procs = live();
        let list = procs.list();
        let me = list
            .iter()
            .find(|proc| proc.pid == own_pid())
            .expect("own pid listed");
        let parent = list
            .iter()
            .find(|proc| proc.pid == me.ppid)
            .expect("parent listed");
        assert!(parent.start_ms > 0.0 && parent.start_ms <= me.start_ms);
        assert_eq!(parent.uid, me.uid);
        assert_eq!(
            procs.path(own_pid()),
            Some(std::env::current_exe().expect("own exe"))
        );
    }

    #[cfg(windows)]
    #[test]
    fn windows_reads_a_spawned_childs_command_line_and_folder() {
        let mut child = sleeper().stdout(Stdio::null()).spawn().expect("spawn ping");
        let procs = live();
        let (args, cwd, path) = (
            procs.args(child.id()),
            procs.cwd(child.id()),
            procs.path(child.id()),
        );
        child.kill().expect("kill ping");
        child.wait().expect("reap ping");
        assert!(
            args.ends_with(&["/c", "ping", "-n", "5", "127.0.0.1"].map(String::from)),
            "{args:?}"
        );
        assert_eq!(cwd, Some(std::env::current_dir().expect("cwd")));
        let path = path.expect("child path");
        assert!(path.ends_with("cmd.exe"), "{path:?}");
    }

    #[cfg(windows)]
    #[test]
    fn windows_lists_the_system_process_but_reads_nothing_of_it() {
        const SYSTEM: u32 = 4;
        let procs = live();
        let list = procs.list();
        let system = list
            .iter()
            .find(|proc| proc.pid == SYSTEM)
            .expect("System listed");
        assert_ne!(system.uid, own_ids().2);
        assert_eq!(procs.path(SYSTEM), None);
        assert_eq!(procs.args(SYSTEM), Vec::<String>::new());
        assert_eq!(procs.cwd(SYSTEM), None);
    }

    #[test]
    fn ipv4_and_ipv6_loopback_on_one_port_collapse() {
        let v6 = std::net::TcpListener::bind("[::1]:0").unwrap();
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
                bind: Bind::Loopback
            }]
        );
    }

    #[test]
    fn a_loopback_and_an_all_interfaces_listener_are_both_found() {
        let loopback = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let all = std::net::TcpListener::bind("[::]:0").unwrap();
        let found = live().listening(own_pid());
        for (listener, bind) in [(&loopback, Bind::Loopback), (&all, Bind::All)] {
            let port = listener.local_addr().unwrap().port();
            assert!(found.contains(&Listener { port, bind }), "{found:?}");
        }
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
        assert_eq!(live().listening(gone_pid()), Vec::<Listener>::new());
    }

    mod props {
        use super::*;
        use proptest::prelude::*;
        use std::net::Ipv4Addr;

        fn listener() -> impl Strategy<Value = Listener> {
            let bind = prop_oneof![
                Just(Bind::Loopback),
                Just(Bind::All),
                (0u8..4).prop_map(|host| Bind::Other(format!("10.0.0.{host}"))),
            ];
            (0u16..5, bind).prop_map(|(port, bind)| Listener { port, bind })
        }

        proptest! {
            #[test]
            fn collapsing_keeps_one_listener_per_port_with_its_widest_bind(
                listeners in prop::collection::vec(listener(), 0..12),
            ) {
                let collapsed = collapse(listeners.clone());
                prop_assert!(collapsed.windows(2).all(|pair| pair[0].port < pair[1].port));
                let ports: std::collections::BTreeSet<u16> = listeners.iter().map(|l| l.port).collect();
                prop_assert_eq!(collapsed.iter().map(|l| l.port).collect::<Vec<_>>(), ports.into_iter().collect::<Vec<_>>());
                for out in &collapsed {
                    let at_port: Vec<&Bind> = listeners.iter().filter(|l| l.port == out.port).map(|l| &l.bind).collect();
                    let widest = at_port.iter().map(|bind| bind.reach()).max().unwrap();
                    prop_assert_eq!(out.bind.reach(), widest);
                    if let Bind::Other(addresses) = &out.bind {
                        let mut seen: Vec<&str> = Vec::new();
                        for bind in &at_port {
                            if let Bind::Other(address) = bind && !seen.contains(&address.as_str()) {
                                seen.push(address);
                            }
                        }
                        prop_assert_eq!(addresses, &seen.join(", "));
                    }
                }
            }

            #[test]
            fn an_ipv4_mapped_address_binds_as_its_ipv4_address(octets in any::<[u8; 4]>()) {
                let v4 = Ipv4Addr::from(octets);
                prop_assert_eq!(Bind::of(IpAddr::V6(v4.to_ipv6_mapped())), Bind::of(IpAddr::V4(v4)));
            }
        }
    }
}

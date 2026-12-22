//! What the Linux process table makes of `/proc` text, kept apart from the file reads so the
//! Mac test run checks it too.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;

use super::{Bind, Listener};

const TCP_LISTEN: &str = "0A";

/// An address as `/proc/net/tcp` prints it: each 32-bit word in the machine's byte order.
fn address(hex: &str, v6: bool) -> Option<IpAddr> {
    let words: Vec<[u8; 4]> = (0..hex.len())
        .step_by(8)
        .map(|at| {
            Some(
                u32::from_str_radix(hex.get(at..at + 8)?, 16)
                    .ok()?
                    .to_ne_bytes(),
            )
        })
        .collect::<Option<_>>()?;
    match (v6, words.as_slice()) {
        (false, [word]) => Some(IpAddr::V4(Ipv4Addr::from(*word))),
        (true, [a, b, c, d]) => {
            let bytes: [u8; 16] = [*a, *b, *c, *d].concat().try_into().ok()?;
            Some(IpAddr::V6(Ipv6Addr::from(bytes)))
        }
        _ => None,
    }
}

/// The listening rows of `/proc/<pid>/net/tcp` (or `tcp6`), by socket inode.
pub fn tcp_listeners(text: &str, v6: bool) -> Vec<(u64, Listener)> {
    text.lines()
        .skip(1)
        .filter_map(|line| {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.get(3) != Some(&TCP_LISTEN) {
                return None;
            }
            let (host, port) = fields.get(1)?.split_once(':')?;
            let listener = Listener {
                port: u16::from_str_radix(port, 16).ok()?,
                bind: Bind::of(address(host, v6)?),
            };
            Some((fields.get(9)?.parse().ok()?, listener))
        })
        .collect()
}

/// The inode in a `socket:[N]` fd link.
pub fn socket_inode(link: &str) -> Option<u64> {
    link.strip_prefix("socket:[")?
        .strip_suffix(']')?
        .parse()
        .ok()
}

/// The `/proc/<pid>/stat` fields the process views use.
#[derive(Clone, Debug, PartialEq)]
pub struct PidStat {
    pub comm: String,
    pub ppid: u32,
    pub pgrp: u32,
    pub utime: u64,
    pub stime: u64,
    /// Clock ticks after boot.
    pub start_ticks: u64,
    pub rss_pages: u64,
}

/// The real uid from `/proc/<pid>/status`.
pub fn status_uid(text: &str) -> Option<u32> {
    text.lines()
        .find_map(|line| line.strip_prefix("Uid:"))?
        .split_whitespace()
        .next()?
        .parse()
        .ok()
}

/// `/proc/<pid>/stat`. The name sits in parentheses and may hold spaces and parentheses itself,
/// so the fields after it start at the last `)`.
pub fn stat(text: &str) -> Option<PidStat> {
    let open = text.find('(')?;
    let close = text.rfind(')')?;
    let comm = text.get(open + 1..close)?.to_string();
    let fields: Vec<&str> = text.get(close + 1..)?.split_whitespace().collect();
    // Numbered as in proc(5) from `state`, field 3.
    let field = |number: usize| fields.get(number - 3)?.parse::<u64>().ok();
    Some(PidStat {
        comm,
        ppid: field(4)? as u32,
        pgrp: field(5)? as u32,
        utime: field(14)?,
        stime: field(15)?,
        start_ticks: field(22)?,
        rss_pages: field(24)?,
    })
}

/// A process's arguments from `/proc/<pid>/cmdline`. A program that retitles itself (Node's
/// `process.title`) writes the title over its arguments and pads the rest with NULs, so trailing
/// empty arguments are dropped.
pub fn cmdline(bytes: &[u8]) -> Vec<String> {
    let end = bytes
        .iter()
        .rposition(|&byte| byte != 0)
        .map_or(0, |last| last + 1);
    let bytes = &bytes[..end];
    if bytes.is_empty() {
        return Vec::new();
    }
    bytes
        .split(|&byte| byte == 0)
        .map(|arg| String::from_utf8_lossy(arg).into_owned())
        .collect()
}

/// A process's binary from its `exe` link, which gains ` (deleted)` once the file is replaced,
/// as an update does to a running program.
pub fn exe_path(link: PathBuf) -> PathBuf {
    match link
        .to_str()
        .and_then(|text| text.strip_suffix(" (deleted)"))
    {
        Some(path) => PathBuf::from(path),
        None => link,
    }
}

/// Seconds since the epoch at boot, from `/proc/stat`'s `btime`.
pub fn boot_time(stat: &str) -> Option<f64> {
    stat.lines()
        .find_map(|line| line.strip_prefix("btime "))?
        .trim()
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stat_parses_names_with_spaces_and_parentheses() {
        let text = "4242 (tmux: (a) b) S 1 4242 4242 34816 4242 4194560 1 0 0 0 150 30 0 0 20 0 1 0 98765 1000000 2500 18446744073709551615";
        let stat = stat(text).unwrap();
        assert_eq!(
            (stat.comm.as_str(), stat.ppid, stat.pgrp),
            ("tmux: (a) b", 1, 4242)
        );
        assert_eq!(
            (stat.utime, stat.stime, stat.start_ticks, stat.rss_pages),
            (150, 30, 98765, 2500)
        );
    }

    #[test]
    fn a_name_cut_inside_a_character_still_parses() {
        let mut bytes =
            b"77 (a\xe6\x97) S 1 77 77 0 77 0 0 0 0 0 5 6 0 0 20 0 1 0 900 0 12".to_vec();
        bytes.extend_from_slice(b"\n");
        let stat = stat(&String::from_utf8_lossy(&bytes)).unwrap();
        assert_eq!((stat.comm.as_str(), stat.ppid), ("a\u{fffd}", 1));
    }

    #[test]
    fn the_real_uid_comes_from_status() {
        let status = "Name:\tssh-agent\nUmask:\t0077\nUid:\t1000\t1000\t1000\t1000\nGid:\t1000\t1000\t1000\t1000\n";
        assert_eq!(status_uid(status), Some(1000));
        assert_eq!(status_uid("Name:\tx\n"), None);
    }

    #[test]
    fn a_truncated_stat_is_none() {
        assert!(stat("4242 (sh) S 1 4242").is_none());
        assert!(stat("").is_none());
    }

    #[test]
    fn cmdline_splits_on_nul_and_keeps_empty_arguments_inside() {
        assert_eq!(
            cmdline(b"node\0\0/x/y.js\0--port\0"),
            ["node", "", "/x/y.js", "--port"]
        );
        assert_eq!(cmdline(b""), Vec::<String>::new());
    }

    #[test]
    fn a_retitled_process_has_its_title_without_the_padding() {
        assert_eq!(cmdline(b"claude\0\0\0\0\0\0"), ["claude"]);
    }

    #[test]
    fn a_replaced_binary_keeps_its_path() {
        assert_eq!(
            exe_path(PathBuf::from("/usr/bin/codex (deleted)")),
            PathBuf::from("/usr/bin/codex")
        );
        assert_eq!(
            exe_path(PathBuf::from("/usr/bin/node")),
            PathBuf::from("/usr/bin/node")
        );
    }

    #[test]
    fn boot_time_is_the_btime_line() {
        let text = "cpu  1 2 3 4\nintr 1 2 3\nbtime 1765700000\nprocesses 99\n";
        assert_eq!(boot_time(text), Some(1765700000.0));
        assert_eq!(boot_time("cpu  1 2 3 4\n"), None);
    }

    #[test]
    fn listen_rows_decode_ports_and_binds() {
        let v4 = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n   0: 0100007F:1F90 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 111 1 0 100 0 0 10 0\n   1: 0100007F:1F91 0100007F:9C40 01 00000000:00000000 00:00000000 00000000  1000        0 112 1 0 100 0 0 10 0\n";
        assert_eq!(
            tcp_listeners(v4, false),
            [(
                111,
                Listener {
                    port: 8080,
                    bind: Bind::Loopback
                }
            )]
        );
        let v6 = "  sl  local_address remote st\n   0: 00000000000000000000000000000000:0BB8 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 221 1\n   1: 0000000000000000FFFF00000100007F:1F90 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 222 1\n   2: 00000000000000000000000001000000:1388 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 223 1\n   3: 0000000000000000FFFF00000501A8C0:0050 00000000000000000000000000000000:0000 0A 00000000:00000000 00:00000000 00000000  1000 0 224 1\n";
        assert_eq!(
            tcp_listeners(v6, true),
            [
                (
                    221,
                    Listener {
                        port: 3000,
                        bind: Bind::All
                    }
                ),
                (
                    222,
                    Listener {
                        port: 8080,
                        bind: Bind::Loopback
                    }
                ),
                (
                    223,
                    Listener {
                        port: 5000,
                        bind: Bind::Loopback
                    }
                ),
                (
                    224,
                    Listener {
                        port: 80,
                        bind: Bind::Other("192.168.1.5".into())
                    }
                ),
            ]
        );
    }

    #[test]
    fn socket_links_give_their_inode() {
        assert_eq!(socket_inode("socket:[4321]"), Some(4321));
        assert_eq!(socket_inode("pipe:[4321]"), None);
        assert_eq!(socket_inode("/dev/null"), None);
    }

    mod props {
        use super::*;
        use proptest::prelude::*;

        /// An address as the kernel prints it: each 32-bit word in the machine's byte order.
        fn kernel_hex(addr: IpAddr) -> String {
            let octets = match addr {
                IpAddr::V4(v4) => v4.octets().to_vec(),
                IpAddr::V6(v6) => v6.octets().to_vec(),
            };
            octets
                .chunks(4)
                .map(|word| format!("{:08X}", u32::from_ne_bytes(word.try_into().unwrap())))
                .collect()
        }

        fn address(v6: bool) -> BoxedStrategy<IpAddr> {
            if v6 {
                prop_oneof![
                    any::<[u8; 16]>().prop_map(|bytes| IpAddr::V6(Ipv6Addr::from(bytes))),
                    any::<[u8; 4]>()
                        .prop_map(|bytes| IpAddr::V6(Ipv4Addr::from(bytes).to_ipv6_mapped())),
                    Just(IpAddr::V6(Ipv6Addr::LOCALHOST)),
                    Just(IpAddr::V6(Ipv6Addr::UNSPECIFIED)),
                ]
                .boxed()
            } else {
                any::<[u8; 4]>()
                    .prop_map(|bytes| IpAddr::V4(Ipv4Addr::from(bytes)))
                    .boxed()
            }
        }

        fn rows(v6: bool) -> impl Strategy<Value = Vec<(IpAddr, u16, bool, u64)>> {
            prop::collection::vec(
                (address(v6), any::<u16>(), any::<bool>(), any::<u64>()),
                0..6,
            )
        }

        proptest! {
            #[test]
            fn a_stat_line_reads_back_whatever_the_name_holds(
                comm in "[a-z ()):]{0,15}",
                fields in prop::collection::vec(0u64..1 << 40, 50),
                ppid in any::<u32>(),
                pgrp in any::<u32>(),
            ) {
                let mut fields = fields;
                fields[4 - 4] = u64::from(ppid);
                fields[5 - 4] = u64::from(pgrp);
                let rest: Vec<String> = fields.iter().map(u64::to_string).collect();
                let text = format!("4242 ({comm}) S {}\n", rest.join(" "));
                let field = |number: usize| fields[number - 4];
                prop_assert_eq!(
                    stat(&text),
                    Some(PidStat {
                        comm,
                        ppid,
                        pgrp,
                        utime: field(14),
                        stime: field(15),
                        start_ticks: field(22),
                        rss_pages: field(24),
                    })
                );
            }

            #[test]
            fn listening_rows_read_back_with_their_bind_port_and_inode(
                (v6, rows) in any::<bool>().prop_flat_map(|v6| (Just(v6), rows(v6))),
            ) {
                let mut text = String::from("  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode\n");
                for (index, (addr, port, listening, inode)) in rows.iter().enumerate() {
                    let state = if *listening { "0A" } else { "01" };
                    text.push_str(&format!(
                        "{index:4}: {}:{port:04X} {}:0000 {state} 00000000:00000000 00:00000000 00000000  1000        0 {inode} 1 0 100 0 0 10 0\n",
                        kernel_hex(*addr),
                        kernel_hex(*addr),
                    ));
                }
                let want: Vec<(u64, Listener)> = rows
                    .iter()
                    .filter(|row| row.2)
                    .map(|&(addr, port, _, inode)| (inode, Listener { port, bind: Bind::of(addr) }))
                    .collect();
                prop_assert_eq!(tcp_listeners(&text, v6), want);
            }

            #[test]
            fn arguments_read_back_from_their_nul_separated_form_without_the_padding(
                args in prop::collection::vec("[a-z é-]{0,5}", 0..5),
                last in "[a-z é-]{1,5}",
                padding in 0usize..8,
            ) {
                let mut args = args;
                args.push(last);
                let mut bytes = args.join("\0").into_bytes();
                bytes.extend(std::iter::repeat_n(0, padding + 1));
                prop_assert_eq!(cmdline(&bytes), args);
            }

            #[test]
            fn a_socket_link_gives_back_its_inode(inode in any::<u64>()) {
                prop_assert_eq!(socket_inode(&format!("socket:[{inode}]")), Some(inode));
            }
        }
    }
}

use std::collections::{BTreeSet, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

const DISCOVERY_PORT: u16 = 5960;
const ESTABLISHED: &str = "01";
const LISTENING: &str = "0A";

pub const THIS_COMPUTER: &str = "this computer";

#[derive(Debug, PartialEq)]
struct Socket<'a> {
    local: (IpAddr, u16),
    remote: IpAddr,
    state: &'a str,
    inode: u64,
}

fn ip(hex: &str) -> Option<IpAddr> {
    let word = |i: usize| u32::from_str_radix(hex.get(i * 8..i * 8 + 8)?, 16).ok().map(u32::to_ne_bytes);
    match hex.len() {
        8 => Some(IpAddr::V4(Ipv4Addr::from(word(0)?))),
        32 => {
            let mut bytes = [0u8; 16];
            for i in 0..4 {
                bytes[i * 4..i * 4 + 4].copy_from_slice(&word(i)?);
            }
            Some(Ipv6Addr::from(bytes).to_canonical())
        }
        _ => None,
    }
}

fn address(field: &str) -> Option<(IpAddr, u16)> {
    let (host, port) = field.split_once(':')?;
    Some((ip(host)?, u16::from_str_radix(port, 16).ok()?))
}

fn socket(line: &str) -> Option<Socket<'_>> {
    let f: Vec<&str> = line.split_whitespace().collect();
    Some(Socket {
        local: address(f.get(1)?)?,
        remote: address(f.get(2)?)?.0,
        state: f.get(3)?,
        inode: f.get(9)?.parse().ok()?,
    })
}

fn connected(table: &str, own: &HashSet<u64>) -> Vec<String> {
    let sockets: Vec<Socket> = table.lines().filter_map(socket).filter(|s| own.contains(&s.inode)).collect();
    let ports: HashSet<u16> = sockets.iter().filter(|s| s.state == LISTENING && s.local.1 != DISCOVERY_PORT).map(|s| s.local.1).collect();
    let peers: BTreeSet<(bool, IpAddr)> = sockets
        .iter()
        .filter(|s| s.state == ESTABLISHED && ports.contains(&s.local.1))
        .map(|s| {
            let here = s.remote.is_loopback() || s.remote == s.local.0;
            (here, if here { IpAddr::V4(Ipv4Addr::LOCALHOST) } else { s.remote })
        })
        .collect();
    peers.into_iter().map(|(here, ip)| if here { THIS_COMPUTER.to_string() } else { ip.to_string() }).collect()
}

fn own_sockets() -> HashSet<u64> {
    let Ok(entries) = std::fs::read_dir("/proc/self/fd") else { return HashSet::new() };
    entries
        .flatten()
        .filter_map(|e| {
            let link = std::fs::read_link(e.path()).ok()?;
            link.to_str()?.strip_prefix("socket:[")?.strip_suffix(']')?.parse().ok()
        })
        .collect()
}

pub fn addresses() -> Vec<String> {
    let mut table = String::new();
    for path in ["/proc/self/net/tcp", "/proc/self/net/tcp6"] {
        table.push_str(&std::fs::read_to_string(path).unwrap_or_default());
    }
    connected(&table, &own_sockets())
}

#[cfg(all(test, target_endian = "little"))]
mod tests {
    use super::*;

    const TABLE: &str = "  sl  local_address rem_address   st tx_queue rx_queue tr tm->when retrnsmt   uid  timeout inode
   0: 00000000:1748 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 10 1 0 100 0 0 10 0
   1: 00000000:1749 00000000:0000 0A 00000000:00000000 00:00000000 00000000  1000        0 11 1 0 100 0 0 10 0
   2: 0A01A8C0:1749 1401A8C0:D6E0 01 00000000:00000000 00:00000000 00000000  1000        0 12 1 0 100 0 0 10 0
   3: 0100007F:1749 0100007F:D6E1 01 00000000:00000000 00:00000000 00000000  1000        0 13 1 0 100 0 0 10 0
   4: 0A01A8C0:1749 0A01A8C0:D6E2 01 00000000:00000000 00:00000000 00000000  1000        0 14 1 0 100 0 0 10 0
   5: 0A01A8C0:1748 1501A8C0:D6E3 01 00000000:00000000 00:00000000 00000000  1000        0 15 1 0 100 0 0 10 0
   6: 0A01A8C0:A000 0101A8C0:0050 01 00000000:00000000 00:00000000 00000000  1000        0 16 1 0 100 0 0 10 0
   7: 0A01A8C0:1749 1601A8C0:D6E4 01 00000000:00000000 00:00000000 00000000  1000        0 99 1 0 100 0 0 10 0
   8: 0000000000000000FFFF00000A01A8C0:1749 0000000000000000FFFF00001701A8C0:D6E5 01 00000000:00000000 00:00000000 00000000  1000        0 17 1 0 100 0 0 10 0
";

    #[test]
    fn lists_who_is_connected_to_the_stream_and_nobody_else() {
        let own: HashSet<u64> = (10..=17).collect();
        assert_eq!(connected(TABLE, &own), ["192.168.1.20", "192.168.1.23", THIS_COMPUTER]);
        assert!(connected(TABLE, &HashSet::new()).is_empty());
    }

    #[test]
    fn reads_both_kinds_of_addresses() {
        assert_eq!(address("0100007F:1749"), Some((IpAddr::V4(Ipv4Addr::LOCALHOST), 5961)));
        assert_eq!(ip("00000000000000000000000001000000"), Some(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert_eq!(ip("0100"), None);
    }
}

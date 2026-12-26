use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;

use crate::adb::{Adb, DEFAULT_PORT};
use crate::error::Result;
use crate::report::Silent;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Found {
    pub address: String,
    /// True when the TV announced itself with Android 11+ wireless debugging.
    pub wireless_debugging: bool,
}

const THREADS: usize = 128;
const WAIT: Duration = Duration::from_millis(500);

/// Finds TVs on every local network this computer is on. Only checks whether the ADB port is
/// open; nothing is sent to the devices, so no TV shows a prompt because of a scan.
pub fn scan(adb: &Adb) -> Result<Vec<Found>> {
    let own: Vec<(Ipv4Addr, Ipv4Addr)> = if_addrs::get_if_addrs()?
        .into_iter()
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(v4) if v4.ip.is_private() => Some((v4.ip, v4.netmask)),
            _ => None,
        })
        .collect();
    let mut hosts: Vec<Ipv4Addr> = own.iter().flat_map(|(ip, mask)| subnet(*ip, *mask)).collect();
    hosts.sort();
    hosts.dedup();

    let next = AtomicUsize::new(0);
    let open = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..THREADS.min(hosts.len()) {
            scope.spawn(|| {
                while let Some(ip) = hosts.get(next.fetch_add(1, Ordering::Relaxed)) {
                    let address = SocketAddr::new(IpAddr::V4(*ip), DEFAULT_PORT);
                    if TcpStream::connect_timeout(&address, WAIT).is_ok() {
                        open.lock().unwrap().push(*ip);
                    }
                }
            });
        }
    });
    let mut open = open.into_inner().unwrap();
    open.sort();

    let mut found: Vec<Found> =
        open.iter().map(|ip| Found { address: format!("{ip}:{DEFAULT_PORT}"), wireless_debugging: false }).collect();
    if let Ok(out) = adb.run(["mdns", "services"], Duration::from_secs(6), &Silent) {
        for service in parse_mdns(&out.text()) {
            if !found.iter().any(|f| f.address == service.address) {
                found.push(service);
            }
        }
    }
    Ok(found)
}

/// Large company networks are cut down to the /24 around this computer.
fn subnet(ip: Ipv4Addr, mask: Ipv4Addr) -> Vec<Ipv4Addr> {
    let ip_bits = u32::from(ip);
    let mask_bits = u32::from(mask).max(u32::from(Ipv4Addr::new(255, 255, 252, 0)));
    let mask_bits = if u32::from(mask) < mask_bits { u32::from(Ipv4Addr::new(255, 255, 255, 0)) } else { mask_bits };
    let first = ip_bits & mask_bits;
    let last = first | !mask_bits;
    (first.saturating_add(1)..last).filter(|h| *h != ip_bits).map(Ipv4Addr::from).collect()
}

fn parse_mdns(text: &str) -> Vec<Found> {
    text.lines()
        .filter(|l| l.contains("_adb-tls-connect._tcp"))
        .filter_map(|l| l.split_whitespace().last())
        .filter(|a| a.parse::<SocketAddr>().is_ok())
        .map(|a| Found { address: a.to_string(), wireless_debugging: true })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn subnets() {
        let home = subnet("192.168.1.10".parse().unwrap(), "255.255.255.0".parse().unwrap());
        assert_eq!(home.len(), 253);
        assert!(home.contains(&"192.168.1.150".parse().unwrap()));
        assert!(!home.contains(&"192.168.1.10".parse().unwrap()));
        assert_eq!(subnet("10.1.2.3".parse().unwrap(), "255.0.0.0".parse().unwrap()).len(), 253);
        assert_eq!(subnet("10.1.2.3".parse().unwrap(), "255.255.252.0".parse().unwrap()).len(), 1021);
        assert!(subnet("10.0.0.1".parse().unwrap(), "255.255.255.255".parse().unwrap()).is_empty());
    }

    #[test]
    fn mdns() {
        let text = "List of discovered mdns services\nadb-ABC-x\t_adb-tls-connect._tcp\t192.168.1.20:41235\nadb-ABC\t_adb-tls-pairing._tcp\t192.168.1.20:37000\n";
        assert_eq!(parse_mdns(text), [Found { address: "192.168.1.20:41235".into(), wireless_debugging: true }]);
    }
}
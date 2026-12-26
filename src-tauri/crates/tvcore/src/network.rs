use std::net::{TcpStream, ToSocketAddrs};
use std::time::{Duration, Instant};

use crate::adb::{Adb, Device, DEFAULT_PORT};
use crate::error::{Error, Result};
use crate::report::Silent;

const PROBE: Duration = Duration::from_millis(1200);
const RESTART: Duration = Duration::from_secs(20);

impl Device {
    /// Makes a device on a USB cable reachable over the network, and returns its new serial.
    /// Android forgets this when it restarts.
    pub fn move_to_network(&self) -> Result<String> {
        let list = self.script("ip -o -4 addr show")?.text();
        let targets: Vec<String> = addresses(&list).iter().map(|ip| format!("{ip}:{DEFAULT_PORT}")).collect();
        if targets.is_empty() {
            return Err(Error::msg("This device is not on a network yet. Connect it to your Wi-Fi first."));
        }
        // Read it now: the cable connection drops while debugging restarts.
        let number = self.getprop("ro.serialno")?;
        // Many TVs already listen, and restarting their debugging would be for nothing.
        if let Some(serial) = self.adb.reach(&targets, &number)? {
            return Ok(serial);
        }
        self.listen_on_network()?;
        let end = Instant::now() + RESTART;
        while Instant::now() < end {
            if let Some(serial) = self.adb.reach(&targets, &number)? {
                return Ok(serial);
            }
            std::thread::sleep(Duration::from_millis(500));
        }
        Err(Error::msg(format!(
            "The device now accepts connections, but this computer cannot reach {}. Check that both are on the same network, and that it is not a guest network.",
            targets.join(" or ")
        )))
    }

    pub fn listen_on_network(&self) -> Result<()> {
        let out = self.run(["tcpip", &DEFAULT_PORT.to_string()], RESTART, &Silent)?;
        let text = format!("{}{}", out.text(), out.stderr);
        if out.code == 0 && text.contains("restarting in TCP mode") {
            return Ok(());
        }
        Err(Error::msg(format!("The device did not switch: {}", text.trim())))
    }

}

impl Adb {
    /// The first target that answers and is the device with this serial number.
    pub fn reach(&self, targets: &[String], number: &str) -> Result<Option<String>> {
        for target in targets {
            let open = target
                .to_socket_addrs()
                .is_ok_and(|mut list| list.any(|a| TcpStream::connect_timeout(&a, PROBE).is_ok()));
            if !open {
                continue;
            }
            let serial = match self.connect(target) {
                Ok(serial) => serial,
                Err(Error::Unauthorized) => return Err(Error::Unauthorized),
                Err(_) => continue,
            };
            if self.device(&serial).getprop("ro.serialno")? == number {
                return Ok(Some(serial));
            }
            self.disconnect(&serial)?;
        }
        Ok(None)
    }
}

/// IPv4 addresses on Wi-Fi or Ethernet, from `ip -o -4 addr show`.
pub(crate) fn addresses(list: &str) -> Vec<String> {
    const OTHER: [&str; 8] = ["lo", "tun", "ppp", "rmnet", "p2p", "rndis", "usb", "dummy"];
    list.lines()
        .filter_map(|line| {
            let name = line.split_whitespace().nth(1)?;
            let address = line.split("inet ").nth(1)?.split(['/', ' ']).next()?;
            (!OTHER.iter().any(|o| name.starts_with(o))).then(|| address.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_home_network_addresses() {
        let list = "1: lo    inet 127.0.0.1/8 scope host lo\n\
            9: tun0    inet 10.8.0.2/24 scope global tun0\n\
            15: wlan0    inet 192.168.1.20/24 brd 192.168.1.255 scope global wlan0\n\
            16: p2p-wlan0-0    inet 192.168.49.1/24 scope global p2p-wlan0-0\n";
        assert_eq!(super::addresses(list), ["192.168.1.20"]);
    }
}
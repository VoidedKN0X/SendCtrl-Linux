// SPDX-License-Identifier: GPL-3.0-only
//! The phone's IPv4 addresses (getifaddrs), for multicast, the subnet scan and the Receive tab.

use std::net::Ipv4Addr;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Iface {
    pub name: String,
    pub addr: Ipv4Addr,
    pub netmask: Ipv4Addr,
}

/// IPv4 addresses of interfaces that are up. Loopback only when `loopback`, and then only
/// loopback: test instances never touch a real network.
pub fn ipv4(loopback: bool) -> Vec<Iface> {
    let mut out = vec![];
    unsafe {
        let mut head: *mut libc::ifaddrs = std::ptr::null_mut();
        if libc::getifaddrs(&mut head) != 0 {
            return out;
        }
        let mut p = head;
        while !p.is_null() {
            let ifa = &*p;
            p = ifa.ifa_next;
            if ifa.ifa_addr.is_null() || (*ifa.ifa_addr).sa_family as i32 != libc::AF_INET {
                continue;
            }
            let flags = ifa.ifa_flags;
            if flags & libc::IFF_UP as u32 == 0 {
                continue;
            }
            let is_lo = flags & libc::IFF_LOOPBACK as u32 != 0;
            if is_lo != loopback {
                continue;
            }
            let sin = &*(ifa.ifa_addr as *const libc::sockaddr_in);
            let addr = Ipv4Addr::from(u32::from_be(sin.sin_addr.s_addr));
            let netmask = if ifa.ifa_netmask.is_null() {
                Ipv4Addr::new(255, 255, 255, 0)
            } else {
                let m = &*(ifa.ifa_netmask as *const libc::sockaddr_in);
                Ipv4Addr::from(u32::from_be(m.sin_addr.s_addr))
            };
            let name = std::ffi::CStr::from_ptr(ifa.ifa_name).to_string_lossy().to_string();
            if loopback && addr != Ipv4Addr::LOCALHOST {
                continue;
            }
            if !usable(&name) {
                continue;
            }
            out.push(Iface { name, addr, netmask });
        }
        libc::freeifaddrs(head);
    }
    out
}

/// Cellular data (rmnet, qmapmux on Qualcomm phones such as the Fairphone, wwan, ccmni) is no place for
/// LocalSend; Wi-Fi, hotspot, Ethernet and USB networking are.
pub fn usable(name: &str) -> bool {
    !["rmnet", "qmapmux", "qmimux", "wwan", "ccmni", "v4-rmnet", "clat"].iter().any(|x| name.starts_with(x))
}

/// The addresses to try in a subnet scan of `iface`: its /24 (as LocalSend does), without itself.
pub fn scan_targets(iface: &Iface) -> Vec<Ipv4Addr> {
    let o = iface.addr.octets();
    (1..=254u8).map(|h| Ipv4Addr::new(o[0], o[1], o[2], h)).filter(|a| *a != iface.addr).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cellular_interfaces_are_left_out() {
        for n in ["wlan0", "usb0", "eth0", "enp3s0", "ap0", "veth0"] {
            assert!(usable(n), "{n}");
        }
        for n in ["rmnet_data0", "qmapmux0.0", "qmapmux0.1", "wwan0", "ccmni1", "qmimux0"] {
            assert!(!usable(n), "{n}");
        }
    }
}

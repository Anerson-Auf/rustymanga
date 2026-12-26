use std::{io, net::Ipv4Addr, ptr};
use windows_sys::Win32::{
    Foundation::ERROR_BUFFER_OVERFLOW,
    NetworkManagement::{
        IpHelper::{
            GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
            GAA_FLAG_SKIP_MULTICAST, GetAdaptersAddresses, GetIfEntry2, IF_TYPE_ETHERNET_CSMACD,
            IF_TYPE_IEEE80211, IP_ADAPTER_ADDRESSES_LH, MIB_IF_ROW2,
        },
        Ndis::IfOperStatusUp,
    },
    Networking::WinSock::{AF_INET, IpDadStatePreferred, SOCKADDR_IN},
};

#[derive(Default)]
struct Candidates(Option<(bool, u32, Ipv4Addr)>);

impl Candidates {
    fn consider(&mut self, hardware: bool, gateway: bool, metric: u32, ip: Ipv4Addr) {
        if hardware && ip.is_private() {
            let rank = (!gateway, metric, ip);
            self.0 = Some(self.0.map_or(rank, |best| best.min(rank)));
        }
    }

    fn best(self) -> io::Result<Ipv4Addr> {
        self.0
            .map(|(_, _, ip)| ip)
            .ok_or_else(|| io::ErrorKind::AddrNotAvailable.into())
    }
}

pub(super) fn physical_ipv4() -> io::Result<Ipv4Addr> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS
        | GAA_FLAG_SKIP_ANYCAST
        | GAA_FLAG_SKIP_MULTICAST
        | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 15 * 1024u32;
    let mut buffer = Vec::<IP_ADAPTER_ADDRESSES_LH>::new();
    for _ in 0..3 {
        buffer.resize(
            (size as usize).div_ceil(size_of::<IP_ADAPTER_ADDRESSES_LH>()),
            Default::default(),
        );
        let code = unsafe {
            GetAdaptersAddresses(
                AF_INET.into(),
                flags,
                ptr::null(),
                buffer.as_mut_ptr(),
                &mut size,
            )
        };
        if code == ERROR_BUFFER_OVERFLOW {
            continue;
        }
        if code != 0 {
            return Err(io::Error::from_raw_os_error(code as i32));
        }

        let mut candidates = Candidates::default();
        let mut next = buffer.as_ptr();
        while let Some(adapter) = unsafe { next.as_ref() } {
            next = adapter.Next;
            if adapter.OperStatus != IfOperStatusUp
                || !matches!(adapter.IfType, IF_TYPE_ETHERNET_CSMACD | IF_TYPE_IEEE80211)
            {
                continue;
            }
            let mut row = MIB_IF_ROW2 {
                InterfaceLuid: adapter.Luid,
                ..Default::default()
            };
            if unsafe { GetIfEntry2(&mut row) } != 0 {
                continue;
            }
            const HARDWARE_INTERFACE: u8 = 1;
            let hardware = row.InterfaceAndOperStatusFlags._bitfield & HARDWARE_INTERFACE != 0;
            let mut address = adapter.FirstUnicastAddress;
            while let Some(unicast) = unsafe { address.as_ref() } {
                address = unicast.Next;
                let socket = &unicast.Address;
                if unicast.DadState != IpDadStatePreferred
                    || socket.iSockaddrLength < size_of::<SOCKADDR_IN>() as i32
                {
                    continue;
                }
                let Some(v4) = (unsafe { socket.lpSockaddr.cast::<SOCKADDR_IN>().as_ref() }) else {
                    continue;
                };
                if v4.sin_family == AF_INET {
                    let octets = unsafe { v4.sin_addr.S_un.S_addr }.to_ne_bytes();
                    candidates.consider(
                        hardware,
                        !adapter.FirstGatewayAddress.is_null(),
                        adapter.Ipv4Metric,
                        octets.into(),
                    );
                }
            }
        }
        return candidates.best();
    }
    Err(io::ErrorKind::AddrNotAvailable.into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tunnel_and_virtual_switch_do_not_override_ethernet() {
        let lan = Ipv4Addr::new(192, 168, 1, 42);
        let mut ips = Candidates::default();
        ips.consider(false, true, 0, Ipv4Addr::new(172, 19, 0, 1));
        ips.consider(false, false, 1, Ipv4Addr::new(172, 29, 208, 1));
        ips.consider(true, false, 1, Ipv4Addr::new(10, 4, 0, 7));
        ips.consider(true, true, 25, lan);
        ips.consider(true, true, 45, Ipv4Addr::new(10, 0, 0, 3));
        assert_eq!(ips.best().unwrap(), lan);
    }
    #[test]
    fn never_advertise_virtual_or_public_addresses() {
        let mut ips = Candidates::default();
        ips.consider(false, true, 0, Ipv4Addr::new(10, 0, 0, 1));
        ips.consider(true, true, 1, Ipv4Addr::new(203, 0, 113, 42));
        assert!(ips.best().is_err());
    }
}

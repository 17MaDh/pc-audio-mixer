//! Announces the server on the local network, so tablets find it by themselves.

use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::time::Duration;

use mdns_sd::{IfKind, IfPredicate, ServiceDaemon, ServiceInfo};
use windows::Win32::Foundation::{ERROR_BUFFER_OVERFLOW, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GAA_FLAG_INCLUDE_GATEWAYS, GetAdaptersAddresses, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::Networking::WinSock::AF_INET;

use crate::server::messages::PROTOCOL;

pub const SERVICE_TYPE: &str = "_pcmixer._tcp.local.";

/// Announces for as long as it exists.
pub struct Announcement {
    daemon: ServiceDaemon,
    fullname: String,
}

impl Announcement {
    pub fn start(server_id: &str, name: &str, port: u16) -> mdns_sd::Result<Self> {
        let daemon = ServiceDaemon::new()?;
        // A tablet given the address of a virtual adapter could not connect,
        // and the server listens on IPv4 only.
        daemon.disable_interface(IfKind::Predicate(IfPredicate::new(|adapter| {
            !adapter.addr.ip().is_ipv4() || !adapter.index.is_some_and(|index| routed_adapters().contains(&index))
        })))?;
        // Windows already answers for the PC's own name, so use a separate one.
        let host = format!("pcmixer-{server_id}.local.");
        let version = PROTOCOL.to_string();
        let properties = [("id", server_id), ("v", version.as_str()), ("name", name)];
        // Addresses are filled in, and kept current, by the daemon.
        let service = ServiceInfo::new(SERVICE_TYPE, name, &host, "", port, &properties[..])?.enable_addr_auto();
        let fullname = service.get_fullname().to_owned();
        daemon.register(service)?;
        Ok(Self { daemon, fullname })
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        // Say goodbye, so tablets do not keep offering a PC that is gone.
        if let Ok(done) = self.daemon.unregister(&self.fullname) {
            let _ = done.recv_timeout(Duration::from_secs(1));
        }
        let _ = self.daemon.shutdown();
    }
}

/// This PC's address on the network it uses to reach other machines.
pub fn local_address() -> Option<Ipv4Addr> {
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    // Sends nothing. It only makes Windows pick the network adapter it would
    // use. The address is one reserved for documentation.
    socket.connect((Ipv4Addr::new(192, 0, 2, 1), 9)).ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(address) if !address.is_unspecified() && !address.is_loopback() => Some(address),
        _ => None,
    }
}

/// The adapters with a router behind them. That leaves out the virtual ones
/// made by Hyper-V, VPNs and the like. Empty if Windows cannot say.
fn routed_adapters() -> Vec<u32> {
    let mut size = 16 * 1024;
    // The list can grow between two calls, so allow a few tries.
    for _ in 0..3 {
        // u64 gives the alignment the structs need.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8)];
        let first = buffer.as_mut_ptr().cast::<IP_ADAPTER_ADDRESSES_LH>();
        // SAFETY: `size` never exceeds the buffer.
        let result = unsafe {
            GetAdaptersAddresses(u32::from(AF_INET.0), GAA_FLAG_INCLUDE_GATEWAYS, None, Some(first), &mut size)
        };
        if result == ERROR_BUFFER_OVERFLOW.0 {
            continue;
        }
        if result != ERROR_SUCCESS.0 {
            break;
        }
        let mut found = Vec::new();
        let mut next: *const IP_ADAPTER_ADDRESSES_LH = first;
        // SAFETY: Windows filled the buffer with a linked list that ends in
        // null, and every pointer stays inside the buffer.
        while let Some(adapter) = unsafe { next.as_ref() } {
            if !adapter.FirstGatewayAddress.is_null() {
                // SAFETY: both halves of this union are plain integers.
                found.push(unsafe { adapter.Anonymous1.Anonymous.IfIndex });
            }
            next = adapter.Next;
        }
        return found;
    }
    tracing::warn!("cannot list network adapters");
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Prints what would be announced: `cargo test announced -- --nocapture`.
    #[test]
    fn announced_adapters_can_be_listed() {
        println!("routed adapters: {:?}, address: {:?}", routed_adapters(), local_address());
    }
}

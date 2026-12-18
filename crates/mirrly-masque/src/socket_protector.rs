//! Windows physical-interface socket binding and endpoint pin refresher for MASQUE.

use std::{
    mem,
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    path::PathBuf,
    sync::{
        Arc, RwLock,
        atomic::{AtomicU8, AtomicU32, AtomicU64, Ordering},
    },
};

use async_trait::async_trait;
use tokio::sync::watch;
use usque_core::WarpIdentity;
use usque_transport::{
    DirectEgressLease, DirectProtocol, EndpointPinRefresher, MasqueTlsIdentity,
    PhysicalNetworkAvailability, PhysicalNetworkSnapshot, STALE_GENERATION_REASON, SocketHandle,
    SocketProtector, TransportError, refresh_endpoint_pin_over_protected_socket,
};
use windows_sys::Win32::Networking::WinSock::{
    IP_UNICAST_IF, IPPROTO_IP, IPPROTO_IPV6, IPV6_UNICAST_IF, SOCKET_ERROR, WSAGetLastError,
    setsockopt,
};

use crate::identity;

#[derive(Debug)]
pub struct WindowsSocketProtector {
    physical_if_index: AtomicU32,
    physical_family_mask: AtomicU8,
    generation: AtomicU64,
    physical_watch: watch::Sender<PhysicalNetworkSnapshot>,
    physical_dns: RwLock<Vec<SocketAddr>>,
}

impl WindowsSocketProtector {
    pub fn new(initial_if_index: u32, initial_family_mask: u8, initial_dns: Vec<IpAddr>) -> Self {
        let generation = 1_u64;
        let (tx, _) = watch::channel(PhysicalNetworkSnapshot {
            generation,
            availability: PhysicalNetworkAvailability::Online {
                ipv4: (initial_family_mask & 1) != 0,
                ipv6: (initial_family_mask & 2) != 0,
            },
        });
        Self {
            physical_if_index: AtomicU32::new(initial_if_index),
            physical_family_mask: AtomicU8::new(initial_family_mask),
            generation: AtomicU64::new(generation),
            physical_watch: tx,
            physical_dns: RwLock::new(
                initial_dns
                    .into_iter()
                    .map(|ip| SocketAddr::new(ip, 53))
                    .collect(),
            ),
        }
    }

    pub fn update_physical_network(&self, if_index: u32, family_mask: u8, dns: Vec<IpAddr>) {
        let prev_if = self.physical_if_index.swap(if_index, Ordering::AcqRel);
        let prev_mask = self.physical_family_mask.swap(family_mask, Ordering::AcqRel);
        if let Ok(mut guard) = self.physical_dns.write() {
            *guard = dns.into_iter().map(|ip| SocketAddr::new(ip, 53)).collect();
        }
        if prev_if != if_index || prev_mask != family_mask {
            let next_gen = self.generation.fetch_add(1, Ordering::AcqRel) + 1;
            let _ = self.physical_watch.send_replace(PhysicalNetworkSnapshot {
                generation: next_gen,
                availability: if if_index == 0 || family_mask == 0 {
                    PhysicalNetworkAvailability::Unknown
                } else {
                    PhysicalNetworkAvailability::Online {
                        ipv4: (family_mask & 1) != 0,
                        ipv6: (family_mask & 2) != 0,
                    }
                },
            });
        }
    }

    fn bind_socket(&self, socket: SocketHandle, remote: SocketAddr) -> Result<(), String> {
        let if_index = self.physical_if_index.load(Ordering::Acquire);
        if if_index == 0 {
            return Ok(());
        }
        bind_socket_to_interface(socket, remote, if_index)
    }
}

#[async_trait]
impl SocketProtector for WindowsSocketProtector {
    fn subscribe_physical_network(&self) -> Option<watch::Receiver<PhysicalNetworkSnapshot>> {
        Some(self.physical_watch.subscribe())
    }

    fn protect(&self, _socket: SocketHandle) -> Result<(), String> {
        Ok(())
    }

    async fn protect_for_target(
        &self,
        socket: SocketHandle,
        remote: SocketAddr,
        _protocol: DirectProtocol,
    ) -> Result<DirectEgressLease, String> {
        let generation = self.generation.load(Ordering::Acquire);
        self.bind_socket(socket, remote)?;
        Ok(DirectEgressLease::for_generation(generation))
    }

    async fn protect_for_target_generation(
        &self,
        socket: SocketHandle,
        remote: SocketAddr,
        _protocol: DirectProtocol,
        expected_generation: u64,
    ) -> Result<DirectEgressLease, String> {
        let actual = self.generation.load(Ordering::Acquire);
        if actual != expected_generation {
            return Err(STALE_GENERATION_REASON.to_owned());
        }
        self.bind_socket(socket, remote)?;
        if self.generation.load(Ordering::Acquire) != expected_generation {
            return Err(STALE_GENERATION_REASON.to_owned());
        }
        Ok(DirectEgressLease::for_generation(expected_generation))
    }

    async fn protect_masque_endpoint_generation(
        &self,
        socket: SocketHandle,
        remote: SocketAddr,
        protocol: DirectProtocol,
        expected_generation: u64,
    ) -> Result<DirectEgressLease, String> {
        self.protect_for_target_generation(socket, remote, protocol, expected_generation)
            .await
    }

    async fn protect_endpoint_preset_dns_generation(
        &self,
        socket: SocketHandle,
        remote: SocketAddr,
        protocol: DirectProtocol,
        expected_generation: u64,
    ) -> Result<DirectEgressLease, String> {
        self.protect_for_target_generation(socket, remote, protocol, expected_generation)
            .await
    }

    fn network_generation(&self) -> Option<u64> {
        Some(self.generation.load(Ordering::Acquire))
    }

    fn endpoint_family_available(&self, endpoint: SocketAddr) -> Option<bool> {
        let mask = self.physical_family_mask.load(Ordering::Acquire);
        if mask == 0 {
            return None;
        }
        if endpoint.is_ipv4() {
            Some((mask & 1) != 0)
        } else {
            Some((mask & 2) != 0)
        }
    }

    fn physical_dns_servers(&self) -> Vec<SocketAddr> {
        self.physical_dns
            .read()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    fn resolve(&self, host: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        let mut addrs: Vec<SocketAddr> = (host, port)
            .to_socket_addrs()
            .map_err(|e| format!("DNS resolution failed for {host}: {e}"))?
            .filter(|a| !a.ip().is_unspecified() && !a.ip().is_multicast())
            .collect();
        addrs.sort();
        addrs.dedup();
        addrs.truncate(16);
        if addrs.is_empty() {
            Err(format!("No addresses resolved for {host}"))
        } else {
            Ok(addrs)
        }
    }
}

fn bind_socket_to_interface(
    socket: SocketHandle,
    remote: SocketAddr,
    interface_index: u32,
) -> Result<(), String> {
    if interface_index == 0 {
        return Err("empty physical interface index".to_owned());
    }
    let value = if remote.is_ipv4() {
        interface_index.to_be()
    } else {
        interface_index
    };
    let (level, optname) = if remote.is_ipv4() {
        (IPPROTO_IP, IP_UNICAST_IF)
    } else {
        (IPPROTO_IPV6, IPV6_UNICAST_IF)
    };
    // SAFETY: socket is an active Win32 SOCKET handle; `value` is aligned stack memory.
    let rc = unsafe {
        setsockopt(
            socket.value() as usize,
            level,
            optname,
            (&raw const value).cast(),
            mem::size_of_val(&value) as i32,
        )
    };
    if rc == SOCKET_ERROR {
        // SAFETY: reads Winsock thread-local last error immediately after setsockopt.
        let code = unsafe { WSAGetLastError() };
        return Err(format!(
            "setsockopt(UNICAST_IF={interface_index}) failed with WSA error {code}"
        ));
    }
    Ok(())
}

pub struct WindowsEndpointPinRefresher {
    data_dir: PathBuf,
    identity: tokio::sync::Mutex<WarpIdentity>,
}

impl WindowsEndpointPinRefresher {
    pub fn new(data_dir: PathBuf, identity: WarpIdentity) -> Self {
        Self {
            data_dir,
            identity: tokio::sync::Mutex::new(identity),
        }
    }
}

#[async_trait]
impl EndpointPinRefresher for WindowsEndpointPinRefresher {
    async fn refresh(
        &self,
        protector: Arc<dyn SocketProtector>,
    ) -> Result<MasqueTlsIdentity, TransportError> {
        let mut guard = self.identity.lock().await;
        let device_name = identity::default_device_name();
        let refresh =
            refresh_endpoint_pin_over_protected_socket(&guard, Some(&device_name), protector)
                .await?;
        let prev_pin = guard.endpoint_pin.clone();
        let prev_v4 = guard.assigned_ipv4;
        let prev_v6 = guard.assigned_ipv6;
        guard.endpoint_pin = refresh.endpoint_pin;
        guard.assigned_ipv4 = refresh.assigned_ipv4;
        guard.assigned_ipv6 = refresh.assigned_ipv6;

        let tls = match MasqueTlsIdentity::from_warp_identity(&guard) {
            Ok(t) => t,
            Err(err) => {
                guard.endpoint_pin = prev_pin;
                guard.assigned_ipv4 = prev_v4;
                guard.assigned_ipv6 = prev_v6;
                return Err(err);
            }
        };
        if let Err(err) = identity::save_identity(&self.data_dir, &guard) {
            guard.endpoint_pin = prev_pin;
            guard.assigned_ipv4 = prev_v4;
            guard.assigned_ipv6 = prev_v6;
            return Err(TransportError::EndpointPinRefresh(err));
        }
        Ok(tls)
    }
}

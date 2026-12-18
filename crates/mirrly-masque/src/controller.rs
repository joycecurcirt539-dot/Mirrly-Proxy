//! End-to-end MASQUE VPN session controller bridging ManagedTunnelRuntime and MirrlyVpnService.

use std::{
    net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, ToSocketAddrs},
    path::PathBuf,
    ptr::NonNull,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use bytes::Bytes;
use ipnet::IpNet;
use mirrly_vpn_service::ipc::{
    DEFAULT_PACKET_RING_CAPACITY, PROTOCOL_VERSION, PacketSessionHandles, ServiceRequest,
    ServiceResponse, TunnelPlanDto,
};
use serde::{Deserialize, Serialize};
use tokio::sync::{Notify, mpsc};
use tokio_util::sync::CancellationToken;
use tracing::{error, info, warn};
use usque_core::{
    AddressFamily, CongestionControlAlgorithm, IpPolicy, Profile, TlsFingerprint, Transport,
    TransportPolicy,
};
use usque_platform::packet_ring::{PacketDirection, SharedPacketRing};
use usque_transport::{
    ManagedTunnelRuntime, MasqueTlsIdentity, NetworkQualityLevel, RuntimeHealth,
};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
    System::{
        Memory::{FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile, UnmapViewOfFile},
        Threading::{INFINITE, SetEvent, WaitForMultipleObjects},
    },
};

use crate::{
    identity::{self, MasqueAccountSummary},
    pipe_client::VpnServiceConnection,
    socket_protector::{WindowsEndpointPinRefresher, WindowsSocketProtector},
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MasqueStartConfig {
    #[serde(default = "default_endpoint_mode")]
    pub endpoint_mode: String, // "automatic" | "custom"
    #[serde(default)]
    pub custom_endpoint_v4: Option<String>,
    #[serde(default)]
    pub custom_endpoint_v6: Option<String>,
    #[serde(default = "default_auto")]
    pub transport: String, // "auto" | "http3" | "http2"
    #[serde(default = "default_bbr3")]
    pub congestion_control: String, // "bbr3" | "bbr" | "cubic" | "reno"
    #[serde(default = "default_chrome")]
    pub tls_fingerprint: String, // "chrome155" | "native"
    #[serde(default = "default_auto")]
    pub ip_policy: String, // "auto" | "prefer_ipv4" | "prefer_ipv6" | "ipv4_only" | "ipv6_only"
    #[serde(default = "default_mtu")]
    pub mtu: u16,
    #[serde(default)]
    pub sni: Option<String>,
    #[serde(default = "default_dns_mode")]
    pub dns_mode: String, // "cloudflare" | "comss" | "google" | "quad9" | "custom"
    #[serde(default)]
    pub custom_dns: Vec<String>,
    #[serde(default = "default_true")]
    pub allow_lan: bool,
    #[serde(default)]
    pub kill_switch: bool,
    #[serde(default)]
    pub bypass_cidrs: Vec<String>,
    #[serde(default)]
    pub bypass_domains: Vec<String>,
}

impl Default for MasqueStartConfig {
    fn default() -> Self {
        Self {
            endpoint_mode: default_endpoint_mode(),
            custom_endpoint_v4: None,
            custom_endpoint_v6: None,
            transport: default_auto(),
            congestion_control: default_bbr3(),
            tls_fingerprint: default_chrome(),
            ip_policy: default_auto(),
            mtu: default_mtu(),
            sni: None,
            dns_mode: default_dns_mode(),
            custom_dns: Vec::new(),
            allow_lan: true,
            kill_switch: false,
            bypass_cidrs: Vec::new(),
            bypass_domains: Vec::new(),
        }
    }
}

fn default_endpoint_mode() -> String {
    "automatic".to_owned()
}
fn default_auto() -> String {
    "auto".to_owned()
}
fn default_bbr3() -> String {
    "bbr3".to_owned()
}
fn default_chrome() -> String {
    "chrome155".to_owned()
}
fn default_dns_mode() -> String {
    "cloudflare".to_owned()
}
fn default_mtu() -> u16 {
    1280
}
fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MasqueStatusSnapshot {
    pub phase: String, // "disconnected" | "connecting" | "connected" | "reconnecting" | "error"
    pub transport: Option<String>,
    pub endpoint: Option<String>,
    pub endpoint_family: Option<String>,
    pub assigned_ipv4: Option<String>,
    pub assigned_ipv6: Option<String>,
    pub mtu: u16,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
    pub tx_rate_bps: u64,
    pub rx_rate_bps: u64,
    pub rtt_ms: Option<u64>,
    pub loss_percent: Option<f64>,
    pub sqi: u8,
    pub reconnect_count: u32,
    pub adapter_name: Option<String>,
    pub connected_since_ms: Option<u64>,
    pub error_message: Option<String>,
}

impl Default for MasqueStatusSnapshot {
    fn default() -> Self {
        Self {
            phase: "disconnected".to_owned(),
            transport: None,
            endpoint: None,
            endpoint_family: None,
            assigned_ipv4: None,
            assigned_ipv6: None,
            mtu: 1280,
            tx_bytes: 0,
            rx_bytes: 0,
            tx_rate_bps: 0,
            rx_rate_bps: 0,
            rtt_ms: None,
            loss_percent: None,
            sqi: 0,
            reconnect_count: 0,
            adapter_name: None,
            connected_since_ms: None,
            error_message: None,
        }
    }
}

struct RunningSession {
    cancel: CancellationToken,
    service: Arc<tokio::sync::Mutex<VpnServiceConnection>>,
    operation_id: Uuid,
    task_handle: tokio::task::JoinHandle<()>,
}

pub struct MasqueController {
    data_dir: PathBuf,
    status: Arc<Mutex<MasqueStatusSnapshot>>,
    session: tokio::sync::Mutex<Option<RunningSession>>,
    busy: AtomicBool,
    startup_cancel: Mutex<Option<CancellationToken>>,
    transition_notify: Notify,
}

struct StartTransitionGuard<'a> {
    busy: &'a AtomicBool,
    startup_cancel: &'a Mutex<Option<CancellationToken>>,
    notify: &'a Notify,
}

impl Drop for StartTransitionGuard<'_> {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.startup_cancel.lock() {
            *guard = None;
        }
        self.busy.store(false, Ordering::Release);
        self.notify.notify_waiters();
    }
}

impl MasqueController {
    pub fn new(data_dir: PathBuf) -> Self {
        Self {
            data_dir,
            status: Arc::new(Mutex::new(MasqueStatusSnapshot::default())),
            session: tokio::sync::Mutex::new(None),
            busy: AtomicBool::new(false),
            startup_cancel: Mutex::new(None),
            transition_notify: Notify::new(),
        }
    }

    pub fn snapshot(&self) -> MasqueStatusSnapshot {
        self.status
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }

    pub async fn account_summary(&self) -> MasqueAccountSummary {
        match identity::load_identity(&self.data_dir) {
            Ok(Some(id)) => MasqueAccountSummary::from_identity(&id, None),
            _ => MasqueAccountSummary::empty(),
        }
    }

    pub async fn start(&self, config: MasqueStartConfig) -> Result<MasqueStatusSnapshot, String> {
        if self.busy.swap(true, Ordering::AcqRel) {
            return Err("MASQUE VPN transition already in progress".to_owned());
        }
        let cancel = CancellationToken::new();
        if let Ok(mut guard) = self.startup_cancel.lock() {
            *guard = Some(cancel.clone());
        }
        let _guard = StartTransitionGuard {
            busy: &self.busy,
            startup_cancel: &self.startup_cancel,
            notify: &self.transition_notify,
        };
        self.start_inner(config, &cancel).await
    }

    async fn start_inner(
        &self,
        config: MasqueStartConfig,
        cancel: &CancellationToken,
    ) -> Result<MasqueStatusSnapshot, String> {
        {
            let guard = self.session.lock().await;
            if guard.is_some() {
                return Ok(self.snapshot());
            }
        }

        if cancel.is_cancelled() {
            self.reset_disconnected();
            return Ok(self.snapshot());
        }

        self.set_status(|s| {
            *s = MasqueStatusSnapshot::default();
            s.phase = "connecting".to_owned();
            s.mtu = config.mtu.clamp(1280, 9000);
        });

        let Some(identity_res) =
            await_cancellable(cancel, identity::ensure_registered_identity(&self.data_dir)).await
        else {
            self.reset_disconnected();
            return Ok(self.snapshot());
        };
        let identity = match identity_res {
            Ok(id) => id,
            Err(err) => {
                self.set_error(&err);
                return Err(err);
            }
        };

        let profile = match build_core_profile(&config) {
            Ok(p) => p,
            Err(err) => {
                self.set_error(&err);
                return Err(err);
            }
        };

        let tls_identity = match MasqueTlsIdentity::from_warp_identity(&identity) {
            Ok(t) => t,
            Err(err) => {
                let msg = err.to_string();
                self.set_error(&msg);
                return Err(msg);
            }
        };

        let mut split_exclusions = parse_split_exclusions(&config.bypass_cidrs);
        for domain in &config.bypass_domains {
            let trimmed = domain.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(addrs) = tokio::net::lookup_host((trimmed, 443)).await {
                for addr in addrs {
                    split_exclusions.push(match addr.ip() {
                        IpAddr::V4(v4) => IpNet::V4(ipnet::Ipv4Net::new(v4, 32).expect("v4 /32")),
                        IpAddr::V6(v6) => IpNet::V6(ipnet::Ipv6Net::new(v6, 128).expect("v6 /128")),
                    });
                }
            }
        }
        split_exclusions.sort();
        split_exclusions.dedup();

        let dns_servers = resolve_dns_servers(&config.dns_mode, &config.custom_dns);
        let endpoint_candidates = build_endpoint_candidates(&profile);
        let primary_endpoint = endpoint_candidates
            .first()
            .copied()
            .unwrap_or_else(|| SocketAddr::new(IpAddr::V4(profile.endpoint.ipv4), profile.endpoint.port));
        let control_api_candidates = resolve_control_api_candidates().await;

        let assigned_v4_net = IpNet::V4(
            ipnet::Ipv4Net::new(identity.assigned_ipv4, 32).expect("assigned v4 /32"),
        );
        let assigned_v6_net = IpNet::V6(
            ipnet::Ipv6Net::new(identity.assigned_ipv6, 128).expect("assigned v6 /128"),
        );

        let initial_v4 = if profile.ip_policy == IpPolicy::Ipv6Only {
            None
        } else {
            Some(assigned_v4_net)
        };
        let initial_v6 = if profile.ip_policy == IpPolicy::Ipv4Only {
            None
        } else {
            Some(assigned_v6_net)
        };

        let operation_id = Uuid::new_v4();
        let plan_dto = TunnelPlanDto {
            profile_id: Uuid::new_v4(),
            endpoint: primary_endpoint,
            endpoint_candidates,
            control_api_candidates,
            mtu: profile.mtu,
            dns_servers,
            split_exclusions,
            allow_lan: config.allow_lan,
            kill_switch: config.kill_switch,
            split_dns: false,
            assigned_ipv4: initial_v4,
            assigned_ipv6: initial_v6,
        };

        let Some(service_res) =
            await_cancellable(cancel, VpnServiceConnection::connect_or_elevate()).await
        else {
            self.reset_disconnected();
            return Ok(self.snapshot());
        };
        let mut service = match service_res {
            Ok(c) => c,
            Err(err) => {
                self.set_error(&err);
                return Err(err);
            }
        };

        // 1. Inspect current physical interface (for IP_UNICAST_IF socket binding)
        let phys_target = if profile.ip_policy == IpPolicy::Ipv6Only {
            SocketAddr::new(IpAddr::V6(profile.endpoint.ipv6), profile.endpoint.port)
        } else {
            SocketAddr::new(IpAddr::V4(profile.endpoint.ipv4), profile.endpoint.port)
        };
        let (if_index, family_mask, phys_dns) = match service
            .request(&ServiceRequest::InspectPhysicalNetwork { target: phys_target })
            .await
        {
            Ok(ServiceResponse::PhysicalNetwork(dto)) => {
                (dto.interface_index, dto.address_family_mask, dto.dns_servers)
            }
            _ => (0, 3, Vec::new()),
        };

        let protector = Arc::new(WindowsSocketProtector::new(
            if_index,
            if family_mask == 0 { 3 } else { family_mask },
            phys_dns,
        ));
        let pin_refresher = Arc::new(WindowsEndpointPinRefresher::new(
            self.data_dir.clone(),
            identity,
        ));

        // 2. Prepare Wintun adapter, endpoint bypass routes, and SharedPacketRing BEFORE capturing default route
        let Some(prep_res) = await_cancellable(
            cancel,
            service.request(&ServiceRequest::PrepareAndStart {
                protocol_version: PROTOCOL_VERSION,
                operation_id,
                plan: plan_dto.clone(),
                ring_capacity: DEFAULT_PACKET_RING_CAPACITY,
            }),
        )
        .await
        else {
            cleanup_aborted_start(None, None, &mut service, operation_id).await;
            self.reset_disconnected();
            return Ok(self.snapshot());
        };
        let (handles, adapter_name) = match prep_res {
            Ok(ServiceResponse::PacketSession {
                handles,
                adapter_name,
                ..
            }) => (handles, adapter_name),
            Ok(other) => {
                let msg = format!("Unexpected PrepareAndStart response: {other:?}");
                self.set_error(&msg);
                return Err(msg);
            }
            Err(err) => {
                self.set_error(&err);
                return Err(err);
            }
        };

        let ring_bridge = match ClientRingBridge::attach(handles) {
            Ok(b) => Arc::new(b),
            Err(err) => {
                cleanup_aborted_start(None, None, &mut service, operation_id).await;
                self.set_error(&err);
                return Err(err);
            }
        };

        // 3. Connect Cloudflare MASQUE (H3 / H2 with Chrome155 TLS + BBR3)
        let Some(runtime_res) = await_cancellable(
            cancel,
            ManagedTunnelRuntime::start_with_refresh(
                &profile,
                tls_identity,
                protector.clone(),
                Some(pin_refresher),
            ),
        )
        .await
        else {
            cleanup_aborted_start(None, Some(ring_bridge), &mut service, operation_id).await;
            self.reset_disconnected();
            return Ok(self.snapshot());
        };
        let runtime = match runtime_res {
            Ok(rt) => rt,
            Err(err) => {
                cleanup_aborted_start(None, Some(ring_bridge), &mut service, operation_id).await;
                let msg = format!("MASQUE handshake failed: {err}");
                self.set_error(&msg);
                return Err(msg);
            }
        };

        // 4. Configure Wintun IPs, DNS, default routes, and optional WFP Kill Switch
        let Some(apply_res) = await_cancellable(
            cancel,
            service.request(&ServiceRequest::ApplyNetworkConfig {
                operation_id,
                plan: plan_dto,
            }),
        )
        .await
        else {
            cleanup_aborted_start(Some(runtime), Some(ring_bridge), &mut service, operation_id)
                .await;
            self.reset_disconnected();
            return Ok(self.snapshot());
        };
        if let Err(err) = apply_res {
            cleanup_aborted_start(Some(runtime), Some(ring_bridge), &mut service, operation_id)
                .await;
            self.set_error(&err);
            return Err(err);
        }

        if cancel.is_cancelled() {
            cleanup_aborted_start(Some(runtime), Some(ring_bridge), &mut service, operation_id)
                .await;
            self.reset_disconnected();
            return Ok(self.snapshot());
        }

        let connected_at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        let initial_path = runtime.path();
        self.set_status(|s| {
            s.phase = "connected".to_owned();
            s.transport = Some(format_transport(initial_path.transport).to_owned());
            s.endpoint = Some(primary_endpoint.to_string());
            s.endpoint_family = Some(format_family(initial_path.endpoint_family).to_owned());
            s.assigned_ipv4 = initial_v4.map(|n| n.addr().to_string());
            s.assigned_ipv6 = initial_v6.map(|n| n.addr().to_string());
            s.mtu = profile.mtu;
            s.sqi = 95;
            s.adapter_name = Some(adapter_name.clone());
            s.connected_since_ms = Some(connected_at_ms);
            s.error_message = None;
        });

        let cancel = CancellationToken::new();
        let service_arc = Arc::new(tokio::sync::Mutex::new(service));
        let task_cancel = cancel.clone();
        let status_arc = Arc::clone(&self.status);
        let service_for_task = Arc::clone(&service_arc);

        let task_handle = tokio::spawn(run_tunnel_supervisor(
            runtime,
            ring_bridge,
            protector,
            service_for_task,
            phys_target,
            task_cancel,
            status_arc,
        ));

        let mut sess_guard = self.session.lock().await;
        *sess_guard = Some(RunningSession {
            cancel,
            service: service_arc,
            operation_id,
            task_handle,
        });

        info!(adapter = %adapter_name, "MASQUE VPN connected cleanly");
        Ok(self.snapshot())
    }

    pub async fn stop(&self) -> Result<MasqueStatusSnapshot, String> {
        if let Ok(mut guard) = self.startup_cancel.lock() {
            if let Some(tok) = guard.take() {
                tok.cancel();
            }
        }

        let mut was_non_idle = false;
        self.set_status(|s| {
            was_non_idle = s.phase != "disconnected";
            if matches!(s.phase.as_str(), "connected" | "connecting" | "reconnecting") {
                s.phase = "disconnecting".to_owned();
            }
        });

        let wait_deadline = tokio::time::Instant::now() + Duration::from_secs(6);
        while self.busy.load(Ordering::Acquire) {
            let notified = self.transition_notify.notified();
            if !self.busy.load(Ordering::Acquire) {
                break;
            }
            if tokio::time::timeout_at(wait_deadline, notified)
                .await
                .is_err()
            {
                break;
            }
        }

        let running = {
            let mut guard = self.session.lock().await;
            guard.take()
        };

        if let Some(sess) = running {
            sess.cancel.cancel();
            let _ = tokio::time::timeout(Duration::from_secs(4), sess.task_handle).await;
            let mut svc = sess.service.lock().await;
            let _ = svc
                .request(&ServiceRequest::TearDown {
                    operation_id: Some(sess.operation_id),
                })
                .await;
        } else if was_non_idle {
            if let Ok(mut svc) = VpnServiceConnection::connect_existing().await {
                let _ = svc
                    .request(&ServiceRequest::TearDown { operation_id: None })
                    .await;
            }
        }

        self.reset_disconnected();
        Ok(self.snapshot())
    }

    pub async fn recover_stale(&self) -> Result<String, String> {
        let mut svc = VpnServiceConnection::connect_or_elevate().await?;
        match svc.request(&ServiceRequest::RecoverStale).await? {
            ServiceResponse::Recovered { detail, .. } => {
                self.reset_disconnected();
                Ok(detail)
            }
            other => Err(format!("Unexpected recover response: {other:?}")),
        }
    }

    fn set_status(&self, f: impl FnOnce(&mut MasqueStatusSnapshot)) {
        if let Ok(mut guard) = self.status.lock() {
            f(&mut guard);
        }
    }

    fn reset_disconnected(&self) {
        self.set_status(|s| {
            *s = MasqueStatusSnapshot::default();
        });
    }

    fn set_error(&self, msg: &str) {
        self.set_status(|s| {
            s.phase = "error".to_owned();
            s.error_message = Some(msg.to_owned());
        });
    }
}

async fn run_tunnel_supervisor(
    mut runtime: ManagedTunnelRuntime,
    ring_bridge: Arc<ClientRingBridge>,
    protector: Arc<WindowsSocketProtector>,
    service: Arc<tokio::sync::Mutex<VpnServiceConnection>>,
    phys_target: SocketAddr,
    cancel: CancellationToken,
    status: Arc<Mutex<MasqueStatusSnapshot>>,
) {
    let sender = match runtime.packet_sender() {
        Ok(s) => s,
        Err(err) => {
            error!(%err, "failed to acquire MASQUE packet sender");
            return;
        }
    };

    // Outbound channel: OS WaitForMultipleObjects thread reads SharedPacketRing -> Tokio pushes to MASQUE
    let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(512);
    let ring_for_out = Arc::clone(&ring_bridge);
    let out_reader_thread = std::thread::Builder::new()
        .name("mirrly-ring-out".to_owned())
        .spawn(move || {
            let handles = [
                ring_for_out.shutdown_event,
                ring_for_out.agent_to_engine_event,
            ];
            let mut pkt = Vec::with_capacity(2048);
            loop {
                // SAFETY: handles remain valid until ClientRingBridge is dropped after thread joins.
                let res = unsafe {
                    WaitForMultipleObjects(handles.len() as u32, handles.as_ptr(), 0, INFINITE)
                };
                if res == WAIT_OBJECT_0 {
                    break;
                }
                if res == WAIT_OBJECT_0 + 1 {
                    while let Ok(true) = ring_for_out
                        .ring
                        .try_pop_into(PacketDirection::AgentToEngine, &mut pkt)
                    {
                        if out_tx.blocking_send(pkt.clone()).is_err() {
                            return;
                        }
                    }
                } else {
                    break;
                }
            }
        });

    let cancel_out = cancel.clone();
    let out_sender_task = tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = cancel_out.cancelled() => break,
                maybe = out_rx.recv() => {
                    let Some(pkt) = maybe else { break; };
                    if sender.send_owned_packet(Bytes::from(pkt)).await.is_err() {
                        break;
                    }
                }
            }
        }
    });

    let monitor = runtime.monitor();
    let mut telemetry_tick = tokio::time::interval(Duration::from_millis(500));
    telemetry_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let mut phys_tick_counter = 0_u32;
    let mut last_tx = 0_u64;
    let mut last_rx = 0_u64;
    let mut last_sample = Instant::now();

    loop {
        tokio::select! {
            _ = cancel.cancelled() => break,
            pkt_res = runtime.receive_packet() => {
                match pkt_res {
                    Ok(pkt) => {
                        if let Ok(true) = ring_bridge.ring.try_push(PacketDirection::EngineToAgent, &pkt) {
                            ring_bridge.signal_engine_to_agent();
                        }
                    }
                    Err(err) => {
                        warn!(%err, "MASQUE runtime receive loop ended");
                        break;
                    }
                }
            }
            _ = telemetry_tick.tick() => {
                let stats = monitor.statistics();
                let health = monitor.health();
                let nq = monitor.network_quality();
                let elapsed = last_sample.elapsed().as_secs_f64().max(0.1);
                let tx_rate = (((stats.bytes_sent.saturating_sub(last_tx)) as f64) / elapsed) as u64;
                let rx_rate = (((stats.bytes_received.saturating_sub(last_rx)) as f64) / elapsed) as u64;
                last_tx = stats.bytes_sent;
                last_rx = stats.bytes_received;
                last_sample = Instant::now();

                let rtt_ms = nq
                    .rtt
                    .smoothed
                    .value
                    .or(nq.rtt.latest.value)
                    .map(|d| d.as_millis() as u64);
                let loss_percent = nq
                    .loss
                    .interval_basis_points
                    .value
                    .map(|bp| (bp as f64) / 100.0);
                let sqi = match nq.level {
                    NetworkQualityLevel::Good => 96,
                    NetworkQualityLevel::Fair => 72,
                    NetworkQualityLevel::Poor => 40,
                    NetworkQualityLevel::LimitedData => 25,
                    NetworkQualityLevel::Disconnected => 5,
                };

                if let Ok(mut guard) = status.lock() {
                    guard.tx_bytes = stats.bytes_sent;
                    guard.rx_bytes = stats.bytes_received;
                    guard.tx_rate_bps = tx_rate;
                    guard.rx_rate_bps = rx_rate;
                    guard.rtt_ms = rtt_ms;
                    guard.loss_percent = loss_percent;
                    guard.sqi = sqi;
                    guard.reconnect_count = health.reconnect_count();
                    guard.transport = Some(format_transport(health.path().transport).to_owned());
                    guard.endpoint_family =
                        Some(format_family(health.path().endpoint_family).to_owned());
                    match &health {
                        RuntimeHealth::Connected { .. } => {
                            guard.phase = "connected".to_owned();
                            guard.error_message = None;
                        }
                        RuntimeHealth::Reconnecting { reason, .. } => {
                            guard.phase = "reconnecting".to_owned();
                            guard.error_message = Some(reason.clone());
                        }
                        RuntimeHealth::Connecting { .. } => {
                            guard.phase = "connecting".to_owned();
                        }
                        RuntimeHealth::Failed { message, .. } => {
                            guard.phase = "error".to_owned();
                            guard.error_message = Some(message.clone());
                        }
                    }
                }

                // Poll physical NIC every ~3 seconds to catch Wi-Fi <-> Ethernet transitions cleanly
                phys_tick_counter += 1;
                if phys_tick_counter % 6 == 0 {
                    if let Ok(mut svc) = service.try_lock() {
                        if let Ok(ServiceResponse::PhysicalNetwork(dto)) = svc
                            .request(&ServiceRequest::InspectPhysicalNetwork { target: phys_target })
                            .await
                        {
                            protector.update_physical_network(
                                dto.interface_index,
                                dto.address_family_mask,
                                dto.dns_servers,
                            );
                        }
                    }
                }
            }
        }
    }

    ring_bridge.signal_shutdown();
    out_sender_task.abort();
    if let Ok(join_handle) = out_reader_thread {
        let _ = join_handle.join();
    }
    runtime.shutdown().await;
}

struct ClientRingBridge {
    mapping_handle: HANDLE,
    engine_to_agent_event: HANDLE,
    agent_to_engine_event: HANDLE,
    shutdown_event: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    ring: SharedPacketRing,
}

// SAFETY: handles are uniquely owned duplicated Win32 handles; SharedPacketRing is SPSC lock-free.
unsafe impl Send for ClientRingBridge {}
// SAFETY: `&ClientRingBridge` shares immutable HANDLE values and lock-free atomic SharedPacketRing.
unsafe impl Sync for ClientRingBridge {}

impl ClientRingBridge {
    fn attach(handles: PacketSessionHandles) -> Result<Self, String> {
        let mapping_handle = handles.mapping_handle as usize as HANDLE;
        let engine_to_agent_event = handles.engine_to_agent_event_handle as usize as HANDLE;
        let agent_to_engine_event = handles.agent_to_engine_event_handle as usize as HANDLE;
        let shutdown_event = handles.shutdown_event_handle as usize as HANDLE;
        if mapping_handle.is_null()
            || engine_to_agent_event.is_null()
            || agent_to_engine_event.is_null()
            || shutdown_event.is_null()
        {
            return Err("Service returned null SharedPacketRing handle".to_owned());
        }
        let mapped_bytes =
            SharedPacketRing::mapped_bytes(handles.ring_capacity).map_err(|e| e.to_string())?;
        // SAFETY: mapping_handle was duplicated into this process with section access.
        let view = unsafe { MapViewOfFile(mapping_handle, FILE_MAP_ALL_ACCESS, 0, 0, mapped_bytes) };
        let Some(ptr) = NonNull::new(view.Value.cast::<u8>()) else {
            return Err("MapViewOfFile failed attaching SharedPacketRing".to_owned());
        };
        // SAFETY: view is mapped and aligned to mapped_bytes initialized by the service.
        let ring = unsafe { SharedPacketRing::attach(ptr, mapped_bytes) }
            .map_err(|e| e.to_string())?;
        Ok(Self {
            mapping_handle,
            engine_to_agent_event,
            agent_to_engine_event,
            shutdown_event,
            view,
            ring,
        })
    }

    fn signal_engine_to_agent(&self) {
        // SAFETY: event handle remains valid until Drop.
        unsafe {
            SetEvent(self.engine_to_agent_event);
        }
    }

    fn signal_shutdown(&self) {
        // SAFETY: event handle remains valid until Drop.
        unsafe {
            SetEvent(self.shutdown_event);
        }
    }
}

impl Drop for ClientRingBridge {
    fn drop(&mut self) {
        self.signal_shutdown();
        // SAFETY: view and handles are uniquely owned by this ClientRingBridge.
        unsafe {
            if !self.view.Value.is_null() {
                UnmapViewOfFile(self.view);
            }
            for h in [
                self.mapping_handle,
                self.engine_to_agent_event,
                self.agent_to_engine_event,
                self.shutdown_event,
            ] {
                if !h.is_null() {
                    CloseHandle(h);
                }
            }
        }
    }
}

fn build_core_profile(cfg: &MasqueStartConfig) -> Result<Profile, String> {
    let mut profile = Profile::default();
    profile.transport = match cfg.transport.trim().to_ascii_lowercase().as_str() {
        "http3" | "h3" => TransportPolicy::Http3,
        "http2" | "h2" => TransportPolicy::Http2,
        _ => TransportPolicy::Auto,
    };
    profile.tls_fingerprint = match cfg.tls_fingerprint.trim().to_ascii_lowercase().as_str() {
        "native" | "default" | "standard" | "none" => TlsFingerprint::Default,
        _ => TlsFingerprint::Chrome155,
    };
    profile.congestion_control = match cfg.congestion_control.trim().to_ascii_lowercase().as_str() {
        "bbr" | "bbr2" => CongestionControlAlgorithm::Bbr,
        "cubic" => CongestionControlAlgorithm::Cubic,
        "reno" => CongestionControlAlgorithm::Reno,
        _ => CongestionControlAlgorithm::Bbr3,
    };
    profile.ip_policy = match cfg.ip_policy.trim().to_ascii_lowercase().as_str() {
        "prefer_ipv4" | "preferipv4" => IpPolicy::PreferIpv4,
        "prefer_ipv6" | "preferipv6" => IpPolicy::PreferIpv6,
        "ipv4_only" | "ipv4only" | "ipv4" => IpPolicy::Ipv4Only,
        "ipv6_only" | "ipv6only" | "ipv6" => IpPolicy::Ipv6Only,
        _ => IpPolicy::Auto,
    };
    profile.mtu = cfg.mtu.clamp(1280, 9000);
    profile.allow_lan = cfg.allow_lan;
    if let Some(sni) = cfg.sni.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        profile.endpoint.sni = sni.to_owned();
    }
    if cfg.endpoint_mode.trim().eq_ignore_ascii_case("custom") {
        if let Some(v4) = cfg.custom_endpoint_v4.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            profile.endpoint.ipv4 = v4.parse().map_err(|_| format!("Invalid IPv4 endpoint: {v4}"))?;
            profile.endpoint.selection = usque_core::EndpointSelection::Custom;
        }
        if let Some(v6) = cfg.custom_endpoint_v6.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            profile.endpoint.ipv6 = v6.parse().map_err(|_| format!("Invalid IPv6 endpoint: {v6}"))?;
            profile.endpoint.selection = usque_core::EndpointSelection::Custom;
        }
    }
    profile.validate().map_err(|e| e.to_string())?;
    Ok(profile)
}

fn build_endpoint_candidates(profile: &Profile) -> Vec<SocketAddr> {
    let port = profile.endpoint.port;
    let mut out = vec![
        SocketAddr::new(IpAddr::V4(profile.endpoint.ipv4), port),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(162, 159, 198, 1)), port),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(162, 159, 198, 2)), port),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(162, 159, 199, 1)), port),
        SocketAddr::new(IpAddr::V4(Ipv4Addr::new(162, 159, 199, 2)), port),
        SocketAddr::new(IpAddr::V6(profile.endpoint.ipv6), port),
        SocketAddr::new(
            IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0x103, 0, 0, 0, 0, 1)),
            port,
        ),
        SocketAddr::new(
            IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0x104, 0, 0, 0, 0, 2)),
            port,
        ),
    ];
    out.sort();
    out.dedup();
    out.truncate(16);
    out
}

async fn resolve_control_api_candidates() -> Vec<SocketAddr> {
    let mut addrs = Vec::new();
    if let Ok(resolved) = ("api.cloudflareclient.com", 443).to_socket_addrs() {
        for a in resolved {
            if !a.ip().is_unspecified() && !a.ip().is_multicast() {
                addrs.push(a);
            }
        }
    }
    if addrs.is_empty() {
        addrs.push(SocketAddr::new(IpAddr::V4(Ipv4Addr::new(162, 159, 138, 6)), 443));
        addrs.push(SocketAddr::new(IpAddr::V4(Ipv4Addr::new(162, 159, 137, 6)), 443));
    }
    addrs.sort();
    addrs.dedup();
    addrs.truncate(8);
    addrs
}

pub fn resolve_dns_servers(mode: &str, custom: &[String]) -> Vec<IpAddr> {
    let norm = mode.trim().to_ascii_lowercase();
    let servers: Vec<IpAddr> = match norm.as_str() {
        "comss" => vec![
            IpAddr::V4(Ipv4Addr::new(83, 220, 169, 155)),
            IpAddr::V4(Ipv4Addr::new(195, 133, 25, 16)),
            IpAddr::V4(Ipv4Addr::new(94, 250, 253, 55)),
            IpAddr::V4(Ipv4Addr::new(212, 109, 195, 93)),
        ],
        "google" => vec![
            IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)),
            IpAddr::V4(Ipv4Addr::new(8, 8, 4, 4)),
            IpAddr::V6(Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8888)),
            IpAddr::V6(Ipv6Addr::new(0x2001, 0x4860, 0x4860, 0, 0, 0, 0, 0x8844)),
        ],
        "quad9" => vec![
            IpAddr::V4(Ipv4Addr::new(9, 9, 9, 9)),
            IpAddr::V4(Ipv4Addr::new(149, 112, 112, 112)),
            IpAddr::V6(Ipv6Addr::new(0x2620, 0x00fe, 0, 0, 0, 0, 0, 0x00fe)),
            IpAddr::V6(Ipv6Addr::new(0x2620, 0x00fe, 0, 0, 0, 0, 0, 9)),
        ],
        "custom" => custom
            .iter()
            .filter_map(|s| s.trim().parse::<Ipv4Addr>().ok().map(IpAddr::V4))
            .take(8)
            .collect(),
        _ => vec![
            IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
            IpAddr::V4(Ipv4Addr::new(1, 0, 0, 1)),
            IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1111)),
            IpAddr::V6(Ipv6Addr::new(0x2606, 0x4700, 0x4700, 0, 0, 0, 0, 0x1001)),
        ],
    };
    if servers.is_empty() {
        vec![
            IpAddr::V4(Ipv4Addr::new(1, 1, 1, 1)),
            IpAddr::V4(Ipv4Addr::new(1, 0, 0, 1)),
        ]
    } else {
        servers
    }
}

fn parse_split_exclusions(raw: &[String]) -> Vec<IpNet> {
    raw.iter()
        .filter_map(|entry| {
            let trimmed = entry.trim();
            if trimmed.is_empty() {
                return None;
            }
            if let Ok(net) = trimmed.parse::<IpNet>() {
                return (net.prefix_len() != 0).then_some(net);
            }
            if let Ok(ip) = trimmed.parse::<IpAddr>() {
                return Some(match ip {
                    IpAddr::V4(v4) => IpNet::V4(ipnet::Ipv4Net::new(v4, 32).expect("v4 /32")),
                    IpAddr::V6(v6) => IpNet::V6(ipnet::Ipv6Net::new(v6, 128).expect("v6 /128")),
                });
            }
            None
        })
        .collect()
}

fn format_transport(t: Transport) -> &'static str {
    match t {
        Transport::Http3 => "HTTP/3",
        Transport::Http2 => "HTTP/2",
    }
}

fn format_family(f: AddressFamily) -> &'static str {
    match f {
        AddressFamily::Ipv4 => "IPv4",
        AddressFamily::Ipv6 => "IPv6",
    }
}

async fn await_cancellable<T, F>(cancel: &CancellationToken, fut: F) -> Option<T>
where
    F: std::future::Future<Output = T>,
{
    tokio::select! {
        biased;
        _ = cancel.cancelled() => None,
        res = fut => Some(res),
    }
}

async fn cleanup_aborted_start(
    runtime: Option<ManagedTunnelRuntime>,
    ring_bridge: Option<Arc<ClientRingBridge>>,
    service: &mut VpnServiceConnection,
    operation_id: Uuid,
) {
    if let Some(mut rt) = runtime {
        rt.shutdown().await;
    }
    drop(ring_bridge);
    let _ = service
        .request(&ServiceRequest::TearDown {
            operation_id: Some(operation_id),
        })
        .await;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_core_profile_accepts_canonical_and_legacy_case() {
        let mut cfg = MasqueStartConfig::default();
        cfg.transport = "H2".to_owned();
        cfg.congestion_control = "CUBIC".to_owned();
        cfg.tls_fingerprint = "NONE".to_owned();
        cfg.ip_policy = "IPV6".to_owned();
        cfg.endpoint_mode = "CUSTOM".to_owned();
        cfg.custom_endpoint_v4 = Some("162.159.198.2".to_owned());

        let prof = build_core_profile(&cfg).expect("valid profile");
        assert_eq!(prof.transport, TransportPolicy::Http2);
        assert_eq!(prof.congestion_control, CongestionControlAlgorithm::Cubic);
        assert_eq!(prof.tls_fingerprint, TlsFingerprint::Default);
        assert_eq!(prof.ip_policy, IpPolicy::Ipv6Only);
        assert_eq!(prof.endpoint.ipv4, Ipv4Addr::new(162, 159, 198, 2));
        assert_eq!(prof.endpoint.selection, usque_core::EndpointSelection::Custom);
    }

    #[test]
    fn resolve_dns_servers_is_case_insensitive() {
        let custom = vec!["9.9.9.10".to_owned()];
        let res = resolve_dns_servers("CUSTOM", &custom);
        assert_eq!(res, vec![IpAddr::V4(Ipv4Addr::new(9, 9, 9, 10))]);
        assert_eq!(resolve_dns_servers("GOOGLE", &[])[0], IpAddr::V4(Ipv4Addr::new(8, 8, 8, 8)));
    }

    #[tokio::test]
    async fn stop_when_disconnected_resets_cleanly_without_service_elevation() {
        let dir = std::env::temp_dir().join(format!("mirrly-masque-test-{}", Uuid::new_v4()));
        let ctrl = MasqueController::new(dir);
        let snap = ctrl.stop().await.expect("stop while idle succeeds");
        assert_eq!(snap.phase, "disconnected");
    }

    #[tokio::test]
    async fn stop_cancels_pending_startup_token_and_resets_phase() {
        let dir = std::env::temp_dir().join(format!("mirrly-masque-test-{}", Uuid::new_v4()));
        let ctrl = Arc::new(MasqueController::new(dir));
        let token = CancellationToken::new();
        {
            let mut g = ctrl.startup_cancel.lock().expect("startup_cancel");
            *g = Some(token.clone());
        }
        ctrl.set_status(|s| {
            s.phase = "connecting".to_owned();
        });
        ctrl.busy.store(true, Ordering::Release);

        let ctrl_bg = Arc::clone(&ctrl);
        let token_bg = token.clone();
        tokio::spawn(async move {
            token_bg.cancelled().await;
            ctrl_bg.busy.store(false, Ordering::Release);
            ctrl_bg.transition_notify.notify_waiters();
        });

        let snap = ctrl.stop().await.expect("stop cancels pending startup");
        assert!(token.is_cancelled());
        assert_eq!(snap.phase, "disconnected");
    }
}

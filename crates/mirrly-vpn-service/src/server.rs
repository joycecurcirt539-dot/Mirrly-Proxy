//! Named Pipe IPC server, tunnel lifecycle coordinator, crash recovery, and Windows SCM host.

use std::{
    env, fs, io, mem,
    net::SocketAddr,
    path::{Path, PathBuf},
    ptr,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use thiserror::Error;
use tokio::{
    net::windows::named_pipe::{NamedPipeServer, ServerOptions},
    sync::Notify,
};
use tracing::{error, info, warn};
use uuid::Uuid;
use windows_sys::Win32::{
    Foundation::WAIT_OBJECT_0,
    Security::SECURITY_ATTRIBUTES,
    System::{
        Services::{
            RegisterServiceCtrlHandlerExW, SERVICE_ACCEPT_PRESHUTDOWN, SERVICE_ACCEPT_SHUTDOWN,
            SERVICE_ACCEPT_STOP, SERVICE_CONTROL_INTERROGATE, SERVICE_CONTROL_PRESHUTDOWN,
            SERVICE_CONTROL_SHUTDOWN, SERVICE_CONTROL_STOP, SERVICE_RUNNING,
            SERVICE_START_PENDING, SERVICE_STATUS, SERVICE_STATUS_HANDLE, SERVICE_STOP_PENDING,
            SERVICE_STOPPED, SERVICE_TABLE_ENTRYW, SERVICE_WIN32_OWN_PROCESS, SetServiceStatus,
            StartServiceCtrlDispatcherW,
        },
        Threading::{
            OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
        },
    },
};

use crate::{
    auth::{AuthenticatedClient, CallerVerificationMode, authenticate_pipe_client, pipe_security_descriptor},
    ipc::{
        PIPE_NAME, PROTOCOL_VERSION, PhysicalNetworkDto, SERVICE_NAME,
        ServiceRequest, ServiceResponse, read_frame, write_frame,
    },
    journal::{
        JournalStore, ManagedDevice, MutationKind, MutationRecord, MutationState, OperationKind,
        RecoveryJournal, RecoveryPhase, MutationReceipt,
    },
    network,
    packet_session::{PacketMapping, PacketPump},
    plan::ValidatedTunnelPlan,
    service_config::{
        ServiceStartModeController, WindowsServiceStartModeController,
        desired_start_mode,
    },
    state_security::secure_agent_state_path,
    wfp,
    wintun::{AdapterRemovalState, WintunAdapter, WintunLibrary},
};

pub fn default_program_data_dir() -> PathBuf {
    let base = env::var_os("ProgramData")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("MirrlyProxy").join("vpn")
}

pub fn default_journal_path() -> PathBuf {
    default_program_data_dir().join("recovery.json")
}

pub fn default_allowed_sha_path() -> PathBuf {
    default_program_data_dir().join("allowed-client.sha256")
}

pub fn resolve_wintun_dll_path() -> Result<PathBuf, ServerError> {
    let exe_dir = env::current_exe()
        .map_err(ServerError::Io)?
        .parent()
        .ok_or_else(|| ServerError::Config("missing service parent dir".to_owned()))?
        .to_path_buf();

    let sibling = exe_dir.join("wintun.dll");
    if sibling.is_file() {
        return Ok(sibling);
    }

    // Fallback for cargo workspace dev runs: check third_party/wintun-0.14.1
    let arch_dir = if cfg!(target_arch = "aarch64") { "arm64" } else { "amd64" };
    let dev_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .map(|root| {
            root.join("third_party")
                .join("wintun-0.14.1")
                .join("wintun")
                .join("bin")
                .join(arch_dir)
                .join("wintun.dll")
        });
    if let Some(p) = dev_path {
        if p.is_file() {
            return Ok(p);
        }
    }

    Err(ServerError::Config(format!(
        "wintun.dll not found next to {}",
        exe_dir.display()
    )))
}

pub fn default_caller_policy(standalone_parent: Option<(u32, PathBuf)>) -> Result<CallerVerificationMode, ServerError> {
    if let Some((parent_pid, allowed_path)) = standalone_parent {
        return Ok(CallerVerificationMode::StandaloneParent {
            parent_pid,
            allowed_path,
        });
    }
    let exe_dir = env::current_exe()
        .map_err(ServerError::Io)?
        .parent()
        .ok_or_else(|| ServerError::Config("missing exe parent".to_owned()))?
        .to_path_buf();
    let allowed = vec![
        exe_dir.join("mirrly-proxy.exe"),
        exe_dir.join("mirrly-desktop.exe"),
    ];
    let sha_file = default_allowed_sha_path();
    Ok(CallerVerificationMode::InstalledService {
        allowed_paths: allowed,
        expected_sha256_file: Some(sha_file),
        pinned_signer: None,
    })
}

pub fn write_install_policy(client_exe: &Path) -> Result<(), ServerError> {
    let sha_path = default_allowed_sha_path();
    secure_agent_state_path(&sha_path).map_err(|e| ServerError::Config(e.to_string()))?;
    let canonical = fs::canonicalize(client_exe).unwrap_or_else(|_| client_exe.to_path_buf());
    let hex = crate::auth::compute_sha256_hex(&canonical).map_err(ServerError::Io)?;
    fs::write(&sha_path, format!("{hex}\n")).map_err(ServerError::Io)?;
    info!(path = %canonical.display(), "recorded allowed desktop client SHA-256 policy");
    Ok(())
}

#[derive(Debug, Error)]
pub enum ServerError {
    #[error("IO error: {0}")]
    Io(#[from] io::Error),
    #[error("configuration error: {0}")]
    Config(String),
    #[error("service error: {0}")]
    Service(String),
}

struct ActiveSession {
    operation_id: Uuid,
    plan: ValidatedTunnelPlan,
    adapter: WintunAdapter,
    mapping: Option<Arc<PacketMapping>>,
    pump: Option<PacketPump>,
    owner_pid: u32,
    wfp_active: bool,
}

struct CoordinatorInner {
    wintun_path: PathBuf,
    wintun: Option<Arc<WintunLibrary>>,
    store: JournalStore,
    journal: RecoveryJournal,
    active: Option<ActiveSession>,
    sc_controller: Option<Arc<dyn ServiceStartModeController>>,
}

impl CoordinatorInner {
    fn new(wintun_path: PathBuf, journal_path: PathBuf, use_scm: bool) -> Result<Self, ServerError> {
        secure_agent_state_path(&journal_path)
            .map_err(|e| ServerError::Config(format!("state dir security failed: {e}")))?;
        let store = JournalStore::new(journal_path);
        let journal = store
            .load_or_clean()
            .unwrap_or_else(|err| {
                warn!(%err, "failed to load recovery journal; falling back to emergency cleanup");
                RecoveryJournal::clean(0)
            });
        let sc_controller: Option<Arc<dyn ServiceStartModeController>> = if use_scm {
            Some(Arc::new(WindowsServiceStartModeController::new(SERVICE_NAME)))
        } else {
            None
        };
        Ok(Self {
            wintun_path,
            wintun: None,
            store,
            journal,
            active: None,
            sc_controller,
        })
    }

    fn ensure_wintun(&mut self) -> Result<Arc<WintunLibrary>, String> {
        if let Some(lib) = &self.wintun {
            return Ok(Arc::clone(lib));
        }
        let lib = WintunLibrary::load(&self.wintun_path).map_err(|e| e.to_string())?;
        self.wintun = Some(Arc::clone(&lib));
        Ok(lib)
    }

    fn save_journal(&mut self) -> Result<(), String> {
        self.store.save(&mut self.journal).map_err(|e| e.to_string())
    }

    fn sync_start_mode(&self) {
        if let Some(ctrl) = &self.sc_controller {
            let ctrl = Arc::clone(ctrl);
            let mode = desired_start_mode(self.journal.phase);
            if let Ok(handle) = tokio::runtime::Handle::try_current() {
                handle.spawn(async move {
                    let _ = ctrl.ensure_start_mode(mode).await;
                });
            }
        }
    }

    fn recover_stale(&mut self) -> Result<(bool, String), String> {
        let mut cleaned = false;
        let mut notes = Vec::new();
        if let Some(mut active) = self.active.take() {
            if let Some(pump) = active.pump.take() {
                let _ = pump.stop();
            }
            drop(active.mapping.take());
            drop(active.adapter);
            cleaned = true;
            notes.push("dropped live tunnel session".to_owned());
        }

        if self.journal.phase != RecoveryPhase::Clean || !self.journal.steps.is_empty() {
            self.journal.phase = RecoveryPhase::Recovering;
            let _ = self.save_journal();

            let adapter_receipt = self.journal.adapter_receipt().cloned();
            let steps: Vec<MutationRecord> = self.journal.steps.drain(..).rev().collect();
            for step in steps {
                if step.state == MutationState::Restored {
                    continue;
                }
                match step.receipt {
                    MutationReceipt::KillSwitch { .. } => {
                        let _ = wfp::restore_kill_switch(&step.receipt);
                        cleaned = true;
                    }
                    MutationReceipt::DefaultRoutes { .. } => {
                        if let Some(ar) = &adapter_receipt {
                            let _ = network::restore_default_routes(&step.receipt, ar);
                        }
                        cleaned = true;
                    }
                    MutationReceipt::Dns { .. } => {
                        let _ = network::restore_dns(&step.receipt);
                        cleaned = true;
                    }
                    MutationReceipt::InterfaceConfiguration { .. } => {
                        let _ = network::restore_interface_configuration(&step.receipt);
                        cleaned = true;
                    }
                    MutationReceipt::EndpointBypass { .. } => {
                        let _ = network::restore_endpoint_bypass(&step.receipt);
                        cleaned = true;
                    }
                    MutationReceipt::WintunAdapter { .. } => {
                        let mut st = AdapterRemovalState::default();
                        let _ = crate::wintun::remove_adapter_if_present(&step.receipt, &mut st);
                        cleaned = true;
                    }
                    MutationReceipt::WfpMetadata { .. } => {
                        let _ = wfp::restore_metadata(&step.receipt);
                    }
                    MutationReceipt::PacketSession { .. } => {}
                }
            }
            notes.push("rolled back journaled state".to_owned());
        }

        if wfp::emergency_remove_kill_switch().is_ok() {
            cleaned = true;
        }
        self.journal = RecoveryJournal::clean(self.journal.generation);
        let _ = self.save_journal();
        self.sync_start_mode();
        Ok((
            cleaned,
            if notes.is_empty() {
                "clean".to_owned()
            } else {
                notes.join("; ")
            },
        ))
    }

    fn prepare_and_start(
        &mut self,
        operation_id: Uuid,
        dto: crate::ipc::TunnelPlanDto,
        ring_capacity: u32,
        client: &AuthenticatedClient,
    ) -> Result<ServiceResponse, (String, String)> {
        if self.active.is_some() || self.journal.phase != RecoveryPhase::Clean {
            let _ = self.recover_stale();
        }
        let plan = ValidatedTunnelPlan::from_dto(dto)
            .map_err(|e| ("INVALID_PLAN".to_owned(), e.to_string()))?;
        let ring_capacity = ring_capacity.clamp(
            usque_platform::packet_ring::MIN_RING_CAPACITY,
            usque_platform::packet_ring::MAX_RING_CAPACITY,
        );

        let wintun = self
            .ensure_wintun()
            .map_err(|e| ("WINTUN_LOAD_FAILED".to_owned(), e))?;

        let adapter_guid = Uuid::new_v4();
        let adapter_name = ManagedDevice::name(adapter_guid);

        self.journal.phase = RecoveryPhase::Preparing;
        self.journal.operation_kind = Some(OperationKind::Tunnel);
        self.journal.operation_id = Some(operation_id);
        self.journal.engine_path = Some(client.identity.exe_path.clone());
        self.journal.plan = Some(plan.clone());
        self.journal.steps.push(MutationRecord {
            kind: MutationKind::WintunAdapter,
            state: MutationState::Intended,
            receipt: MutationReceipt::WintunAdapter {
                adapter_name: adapter_name.clone(),
                adapter_guid,
                interface_luid: 0,
            },
        });
        let _ = self.save_journal();

        let adapter = wintun
            .create_adapter(&adapter_name, adapter_guid)
            .map_err(|e| {
                let _ = self.recover_stale();
                ("WINTUN_CREATE_FAILED".to_owned(), e.to_string())
            })?;
        let adapter_luid = adapter.luid();
        if let Some(last) = self.journal.steps.last_mut() {
            last.state = MutationState::Applied;
            last.receipt = MutationReceipt::WintunAdapter {
                adapter_name: adapter_name.clone(),
                adapter_guid,
                interface_luid: adapter_luid,
            };
        }
        let _ = self.save_journal();

        // Apply physical endpoint bypass routes BEFORE default routes so QUIC/H2 tunnel traffic exits via physical NIC.
        let mut bypass_receipt = network::plan_endpoint_bypass(
            &plan.endpoint_candidates,
            &plan.control_api_candidates,
        )
        .map_err(|e| {
            let _ = self.recover_stale();
            ("ENDPOINT_BYPASS_FAILED".to_owned(), e.to_string())
        })?;
        self.journal.steps.push(MutationRecord {
            kind: MutationKind::EndpointBypass,
            state: MutationState::Intended,
            receipt: bypass_receipt.clone(),
        });
        let _ = self.save_journal();
        if let Err(err) = network::apply_endpoint_bypass(&mut bypass_receipt) {
            let _ = self.recover_stale();
            return Err(("ENDPOINT_BYPASS_FAILED".to_owned(), err.to_string()));
        }
        if let Some(last) = self.journal.steps.last_mut() {
            last.state = MutationState::Applied;
            last.receipt = bypass_receipt;
        }

        let session = adapter.start_session(0x40_0000).map_err(|e| {
            let _ = self.recover_stale();
            ("WINTUN_SESSION_FAILED".to_owned(), e.to_string())
        })?;

        let (mapping, handles) =
            PacketMapping::create(ring_capacity, client.process_handle()).map_err(|e| {
                let _ = self.recover_stale();
                ("PACKET_RING_FAILED".to_owned(), e.to_string())
            })?;
        let pump = PacketPump::start(session, Arc::clone(&mapping)).map_err(|e| {
            crate::packet_session::close_remote_packet_handles(client.process_handle(), &handles);
            let _ = self.recover_stale();
            ("PACKET_PUMP_FAILED".to_owned(), e.to_string())
        })?;

        self.journal.steps.push(MutationRecord {
            kind: MutationKind::PacketSession,
            state: MutationState::Applied,
            receipt: MutationReceipt::PacketSession {
                session_id: Uuid::new_v4(),
                ring_capacity,
            },
        });
        self.journal.phase = RecoveryPhase::Prepared;
        let _ = self.save_journal();
        self.sync_start_mode();

        self.active = Some(ActiveSession {
            operation_id,
            plan,
            adapter,
            mapping: Some(mapping),
            pump: Some(pump),
            owner_pid: client.identity.pid,
            wfp_active: false,
        });

        Ok(ServiceResponse::PacketSession {
            operation_id,
            handles,
            adapter_luid,
            adapter_name,
        })
    }

    fn apply_network_config(
        &mut self,
        operation_id: Uuid,
        dto: crate::ipc::TunnelPlanDto,
    ) -> Result<ServiceResponse, (String, String)> {
        let plan = ValidatedTunnelPlan::from_dto(dto)
            .map_err(|e| ("INVALID_PLAN".to_owned(), e.to_string()))?;

        let (adapter_luid, engine_path) = {
            let active = self.active.as_ref().ok_or_else(|| {
                ("NO_ACTIVE_TUNNEL".to_owned(), "No prepared tunnel session".to_owned())
            })?;
            if active.operation_id != operation_id {
                return Err((
                    "OPERATION_MISMATCH".to_owned(),
                    "Operation ID does not match active tunnel".to_owned(),
                ));
            }
            let engine_path = self
                .journal
                .engine_path
                .clone()
                .ok_or_else(|| ("MISSING_ENGINE_PATH".to_owned(), "missing client path".to_owned()))?;
            (active.adapter.luid(), engine_path)
        };

        // 1. Interface addresses + MTU
        let mut iface_receipt =
            network::plan_interface_configuration(adapter_luid, &plan).map_err(|e| {
                let _ = self.recover_stale();
                ("IFACE_CONFIG_FAILED".to_owned(), e.to_string())
            })?;
        self.journal.steps.push(MutationRecord {
            kind: MutationKind::InterfaceConfiguration,
            state: MutationState::Intended,
            receipt: iface_receipt.clone(),
        });
        let _ = self.save_journal();
        network::apply_interface_configuration(&mut iface_receipt, &plan).map_err(|e| {
            let _ = self.recover_stale();
            ("IFACE_CONFIG_FAILED".to_owned(), e.to_string())
        })?;
        if let Some(last) = self.journal.steps.last_mut() {
            last.state = MutationState::Applied;
            last.receipt = iface_receipt;
        }

        // 2. DNS settings on Wintun adapter
        let dns_receipt = network::plan_dns(adapter_luid, &plan).map_err(|e| {
            let _ = self.recover_stale();
            ("DNS_CONFIG_FAILED".to_owned(), e.to_string())
        })?;
        self.journal.steps.push(MutationRecord {
            kind: MutationKind::Dns,
            state: MutationState::Intended,
            receipt: dns_receipt.clone(),
        });
        let _ = self.save_journal();
        let applied_dns = network::apply_dns(dns_receipt, &plan).map_err(|e| {
            let _ = self.recover_stale();
            ("DNS_CONFIG_FAILED".to_owned(), e.to_string())
        })?;
        if let Some(last) = self.journal.steps.last_mut() {
            last.state = MutationState::Applied;
            last.receipt = applied_dns;
        }

        // 3. Default routes + split exclusions on physical gateway
        let mut routes_receipt =
            network::plan_default_routes(adapter_luid, &plan).map_err(|e| {
                let _ = self.recover_stale();
                ("ROUTES_CONFIG_FAILED".to_owned(), e.to_string())
            })?;
        self.journal.steps.push(MutationRecord {
            kind: MutationKind::DefaultRoutes,
            state: MutationState::Intended,
            receipt: routes_receipt.clone(),
        });
        let _ = self.save_journal();
        network::apply_default_routes(&mut routes_receipt).map_err(|e| {
            let _ = self.recover_stale();
            ("ROUTES_CONFIG_FAILED".to_owned(), e.to_string())
        })?;
        if let Some(last) = self.journal.steps.last_mut() {
            last.state = MutationState::Applied;
            last.receipt = routes_receipt;
        }

        // 4. Optional WFP Kill Switch
        if plan.kill_switch {
            let meta = wfp::plan_metadata();
            self.journal.steps.push(MutationRecord {
                kind: MutationKind::WfpMetadata,
                state: MutationState::Intended,
                receipt: meta.clone(),
            });
            let applied_meta = wfp::apply_metadata(meta).map_err(|e| {
                let _ = self.recover_stale();
                ("WFP_FAILED".to_owned(), e.to_string())
            })?;
            if let Some(last) = self.journal.steps.last_mut() {
                last.state = MutationState::Applied;
                last.receipt = applied_meta;
            }

            let ks_receipt = wfp::plan_kill_switch(&plan, adapter_luid).map_err(|e| {
                let _ = self.recover_stale();
                ("WFP_FAILED".to_owned(), e.to_string())
            })?;
            self.journal.steps.push(MutationRecord {
                kind: MutationKind::KillSwitch,
                state: MutationState::Intended,
                receipt: ks_receipt.clone(),
            });
            let _ = self.save_journal();
            let applied_ks = wfp::apply_kill_switch(ks_receipt, &plan, adapter_luid, &engine_path)
                .map_err(|e| {
                    let _ = self.recover_stale();
                    ("WFP_FAILED".to_owned(), e.to_string())
                })?;
            if let Some(last) = self.journal.steps.last_mut() {
                last.state = MutationState::Applied;
                last.receipt = applied_ks;
            }
            if let Some(active) = self.active.as_mut() {
                active.wfp_active = true;
            }
        }

        if let Some(active) = self.active.as_mut() {
            active.plan = plan.clone();
        }
        self.journal.plan = Some(plan);
        self.journal.phase = RecoveryPhase::Active;
        let _ = self.save_journal();
        self.sync_start_mode();

        Ok(ServiceResponse::Applied {
            operation_id,
            adapter_luid,
        })
    }

    fn inspect_physical_network(&self, target: SocketAddr) -> Result<PhysicalNetworkDto, String> {
        let tunnel_luid = self
            .active
            .as_ref()
            .map(|a| a.adapter.luid())
            .unwrap_or(0);
        // network::current_physical_interface requires nonzero tunnel_luid when avoiding tunnel;
        // pass sentinel 1 when inactive so no real LUID is matched as tunnel.
        let safe_luid = if tunnel_luid == 0 { 1 } else { tunnel_luid };
        let bypasses: Vec<_> = self
            .journal
            .steps
            .iter()
            .filter_map(|s| match &s.receipt {
                MutationReceipt::EndpointBypass { created } => Some(created),
                _ => None,
            })
            .flatten()
            .filter(|r| r.owned)
            .cloned()
            .collect();
        let info = network::current_physical_interface(target, safe_luid, &bypasses)
            .map_err(|e| e.to_string())?;
        Ok(PhysicalNetworkDto {
            interface_luid: info.interface_luid,
            interface_index: info.interface_index,
            dns_servers: info.dns_servers,
            address_family_mask: info.address_family_mask,
            route_fingerprint: info.route_fingerprint,
        })
    }
}

pub fn recover_for_maintenance() -> Result<(), ServerError> {
    let coordinator = CoordinatorInner::new(
        resolve_wintun_dll_path()?,
        default_journal_path(),
        false,
    )?;
    let shared = Mutex::new(coordinator);
    let mut guard = shared.lock().expect("recover lock");
    let (_, detail) = guard
        .recover_stale()
        .map_err(ServerError::Service)?;
    info!(detail, "maintenance recovery complete");
    Ok(())
}

pub async fn run_pipe_server(
    pipe_name: String,
    policy: CallerVerificationMode,
    shutdown: Arc<AtomicBool>,
    shutdown_notify: Arc<Notify>,
    use_scm: bool,
) -> Result<(), ServerError> {
    let wintun_path = resolve_wintun_dll_path()?;
    let journal_path = default_journal_path();
    let coordinator = Arc::new(Mutex::new(CoordinatorInner::new(
        wintun_path,
        journal_path,
        use_scm,
    )?));

    // Recover any leftover routes/WFP/adapter state left by an unclean shutdown.
    {
        let mut guard = coordinator.lock().expect("startup recover lock");
        let (cleaned, detail) = guard.recover_stale().map_err(ServerError::Service)?;
        if cleaned {
            warn!(detail, "cleaned up stale VPN state during startup");
        }
    }

    let mut server = create_pipe_instance(&pipe_name, true)?;
    info!(pipe = %pipe_name, "MirrlyVpnService listening");

    loop {
        tokio::select! {
            _ = shutdown_notify.notified() => {
                info!("service shutdown notified");
                break;
            }
            conn = server.connect() => {
                match conn {
                    Ok(()) => {
                        let connected = server;
                        server = create_pipe_instance(&pipe_name, false)?;
                        let coord = Arc::clone(&coordinator);
                        let pol = policy.clone();
                        tokio::spawn(async move {
                            handle_client_connection(connected, &pol, coord).await;
                        });
                    }
                    Err(err) => {
                        error!(%err, "Named Pipe connect failed");
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        if shutdown.load(Ordering::Acquire) {
                            break;
                        }
                    }
                }
            }
        }
    }

    let mut guard = coordinator.lock().expect("shutdown recover lock");
    let _ = guard.recover_stale();
    Ok(())
}

async fn handle_client_connection(
    mut pipe: NamedPipeServer,
    policy: &CallerVerificationMode,
    coordinator: Arc<Mutex<CoordinatorInner>>,
) {
    use std::os::windows::io::AsRawHandle;
    let raw_handle = pipe.as_raw_handle() as windows_sys::Win32::Foundation::HANDLE;
    let client = match authenticate_pipe_client(raw_handle, policy) {
        Ok(c) => c,
        Err(err) => {
            warn!(%err, "rejected unauthorized Named Pipe client");
            let _ = write_frame(
                &mut pipe,
                &ServiceResponse::Error {
                    code: "UNAUTHORIZED".to_owned(),
                    message: err.to_string(),
                },
            )
            .await;
            return;
        }
    };

    let client_pid = client.identity.pid;
    let coord_watch = Arc::clone(&coordinator);
    let watcher = std::thread::spawn(move || {
        // SAFETY: request wait synchronization access on verified PID.
        let handle = unsafe { OpenProcess(PROCESS_SYNCHRONIZE, 0, client_pid) };
        if !handle.is_null() {
            // SAFETY: handle is open and valid until WaitForSingleObject completes.
            let res = unsafe { WaitForSingleObject(handle, windows_sys::Win32::System::Threading::INFINITE) };
            // SAFETY: close opened handle.
            unsafe { windows_sys::Win32::Foundation::CloseHandle(handle) };
            if res == WAIT_OBJECT_0 {
                let mut guard = coord_watch.lock().expect("pid exit cleanup");
                if guard.active.as_ref().is_some_and(|a| a.owner_pid == client_pid) {
                    warn!(client_pid, "desktop client exited while VPN active; rolling back tunnel");
                    let _ = guard.recover_stale();
                }
            }
        }
    });

    loop {
        let req: ServiceRequest = match read_frame(&mut pipe).await {
            Ok(r) => r,
            Err(_) => break,
        };
        let resp = match req {
            ServiceRequest::Ping { protocol_version } => {
                if protocol_version != PROTOCOL_VERSION {
                    ServiceResponse::Error {
                        code: "PROTOCOL_MISMATCH".to_owned(),
                        message: format!("expected v{PROTOCOL_VERSION}, got v{protocol_version}"),
                    }
                } else {
                    let guard = coordinator.lock().expect("ping lock");
                    ServiceResponse::Pong {
                        protocol_version: PROTOCOL_VERSION,
                        service_pid: std::process::id(),
                        phase: format!("{:?}", guard.journal.phase),
                    }
                }
            }
            ServiceRequest::GetState => {
                let guard = coordinator.lock().expect("state lock");
                ServiceResponse::State {
                    phase: format!("{:?}", guard.journal.phase),
                    operation_id: guard.journal.operation_id,
                    adapter_luid: guard.active.as_ref().map(|a| a.adapter.luid()),
                }
            }
            ServiceRequest::PrepareAndStart {
                protocol_version,
                operation_id,
                plan,
                ring_capacity,
            } => {
                if protocol_version != PROTOCOL_VERSION {
                    ServiceResponse::Error {
                        code: "PROTOCOL_MISMATCH".to_owned(),
                        message: format!("expected v{PROTOCOL_VERSION}"),
                    }
                } else {
                    let mut guard = coordinator.lock().expect("prepare lock");
                    match guard.prepare_and_start(operation_id, plan, ring_capacity, &client) {
                        Ok(r) => r,
                        Err((code, message)) => ServiceResponse::Error { code, message },
                    }
                }
            }
            ServiceRequest::ApplyNetworkConfig { operation_id, plan } => {
                let mut guard = coordinator.lock().expect("apply lock");
                match guard.apply_network_config(operation_id, plan) {
                    Ok(r) => r,
                    Err((code, message)) => ServiceResponse::Error { code, message },
                }
            }
            ServiceRequest::TearDown { operation_id: _ } => {
                let mut guard = coordinator.lock().expect("teardown lock");
                match guard.recover_stale() {
                    Ok(_) => ServiceResponse::TornDown,
                    Err(message) => ServiceResponse::Error {
                        code: "TEARDOWN_FAILED".to_owned(),
                        message,
                    },
                }
            }
            ServiceRequest::InspectPhysicalNetwork { target } => {
                let guard = coordinator.lock().expect("inspect lock");
                match guard.inspect_physical_network(target) {
                    Ok(dto) => ServiceResponse::PhysicalNetwork(dto),
                    Err(message) => ServiceResponse::Error {
                        code: "PHYSICAL_INSPECT_FAILED".to_owned(),
                        message,
                    },
                }
            }
            ServiceRequest::RecoverStale => {
                let mut guard = coordinator.lock().expect("recover lock");
                match guard.recover_stale() {
                    Ok((cleaned, detail)) => ServiceResponse::Recovered { cleaned, detail },
                    Err(message) => ServiceResponse::Error {
                        code: "RECOVER_FAILED".to_owned(),
                        message,
                    },
                }
            }
        };

        if write_frame(&mut pipe, &resp).await.is_err() {
            break;
        }
    }
    drop(watcher);
}

fn create_pipe_instance(pipe_name: &str, first: bool) -> io::Result<NamedPipeServer> {
    let sd = pipe_security_descriptor()?;
    let mut attrs = SECURITY_ATTRIBUTES {
        nLength: mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: 0,
    };
    let mut opts = ServerOptions::new();
    opts.first_pipe_instance(first).reject_remote_clients(true);
    // SAFETY: attrs and sd remain live during CreateNamedPipeW.
    unsafe { opts.create_with_security_attributes_raw(pipe_name, (&mut attrs as *mut SECURITY_ATTRIBUTES).cast()) }
}

static SCM_STATE: OnceLock<Arc<ScmControlState>> = OnceLock::new();

struct ScmControlState {
    status_handle: Mutex<SERVICE_STATUS_HANDLE>,
    shutdown: Arc<AtomicBool>,
    notify: Arc<Notify>,
}

// SAFETY: SERVICE_STATUS_HANDLE is an opaque process-wide SCM token.
unsafe impl Send for ScmControlState {}
unsafe impl Sync for ScmControlState {}

pub fn run_windows_service() -> Result<(), ServerError> {
    let shutdown = Arc::new(AtomicBool::new(false));
    let notify = Arc::new(Notify::new());
    let _ = SCM_STATE.set(Arc::new(ScmControlState {
        status_handle: Mutex::new(ptr::null_mut()),
        shutdown,
        notify,
    }));

    let mut name: Vec<u16> = SERVICE_NAME.encode_utf16().chain([0]).collect();
    let table = [
        SERVICE_TABLE_ENTRYW {
            lpServiceName: name.as_mut_ptr(),
            lpServiceProc: Some(service_main),
        },
        SERVICE_TABLE_ENTRYW {
            lpServiceName: ptr::null_mut(),
            lpServiceProc: None,
        },
    ];
    // SAFETY: table is null-terminated and lives for StartServiceCtrlDispatcherW.
    if unsafe { StartServiceCtrlDispatcherW(table.as_ptr()) } == 0 {
        return Err(ServerError::Io(io::Error::last_os_error()));
    }
    Ok(())
}

unsafe extern "system" fn service_main(_argc: u32, _argv: *mut *mut u16) {
    let Some(state) = SCM_STATE.get() else {
        return;
    };
    let name: Vec<u16> = SERVICE_NAME.encode_utf16().chain([0]).collect();
    // SAFETY: service name and handler live for service process lifetime.
    let handle = unsafe { RegisterServiceCtrlHandlerExW(name.as_ptr(), Some(service_ctrl_handler), ptr::null_mut()) };
    if handle.is_null() {
        return;
    }
    *state.status_handle.lock().expect("scm handle") = handle;
    report_scm_status(handle, SERVICE_START_PENDING, 0);

    let exit_code = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
        Ok(rt) => match default_caller_policy(None) {
            Ok(policy) => {
                report_scm_status(handle, SERVICE_RUNNING, 0);
                let res = rt.block_on(run_pipe_server(
                    PIPE_NAME.to_owned(),
                    policy,
                    Arc::clone(&state.shutdown),
                    Arc::clone(&state.notify),
                    true,
                ));
                if let Err(err) = res {
                    error!(%err, "service loop exited with error");
                    1
                } else {
                    0
                }
            }
            Err(err) => {
                error!(%err, "failed to build caller policy");
                1
            }
        },
        Err(err) => {
            error!(%err, "failed to start tokio runtime");
            1
        }
    };
    report_scm_status(handle, SERVICE_STOPPED, exit_code);
}

unsafe extern "system" fn service_ctrl_handler(
    control: u32,
    _event_type: u32,
    _event_data: *mut std::ffi::c_void,
    _context: *mut std::ffi::c_void,
) -> u32 {
    let Some(state) = SCM_STATE.get() else {
        return 0;
    };
    let handle = *state.status_handle.lock().expect("scm ctrl lock");
    match control {
        SERVICE_CONTROL_STOP | SERVICE_CONTROL_SHUTDOWN | SERVICE_CONTROL_PRESHUTDOWN => {
            report_scm_status(handle, SERVICE_STOP_PENDING, 0);
            state.shutdown.store(true, Ordering::Release);
            state.notify.notify_waiters();
            0
        }
        SERVICE_CONTROL_INTERROGATE => 0,
        _ => 120,
    }
}

fn report_scm_status(handle: SERVICE_STATUS_HANDLE, state: u32, win32_exit_code: u32) {
    if handle.is_null() {
        return;
    }
    let controls = if state == SERVICE_RUNNING {
        SERVICE_ACCEPT_STOP | SERVICE_ACCEPT_SHUTDOWN | SERVICE_ACCEPT_PRESHUTDOWN
    } else {
        0
    };
    let mut status = SERVICE_STATUS {
        dwServiceType: SERVICE_WIN32_OWN_PROCESS,
        dwCurrentState: state,
        dwControlsAccepted: controls,
        dwWin32ExitCode: win32_exit_code,
        dwServiceSpecificExitCode: 0,
        dwCheckPoint: 0,
        dwWaitHint: if state == SERVICE_START_PENDING || state == SERVICE_STOP_PENDING {
            5_000
        } else {
            0
        },
    };
    // SAFETY: valid SCM status handle and initialized SERVICE_STATUS.
    unsafe {
        SetServiceStatus(handle, &mut status);
    }
}

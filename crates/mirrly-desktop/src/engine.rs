//! Safe desktop wrapper over canonical C:\projects\Mirrly dev\mirrlyengine.

use std::{
    ffi::{CStr, CString},
    net::{TcpListener, TcpStream},
    os::raw::{c_char, c_int},
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    config::{DesktopConfig, clean_hex_32},
    logs,
};

const DEFAULT_DC_IPS: &str =
    "1:149.154.175.50,2:149.154.167.51,3:149.154.175.100,4:149.154.167.91,5:91.108.56.130,203:91.105.192.100";

const FLOWSEAL_DEFAULT_TEST_DOMAIN: &str = "pclead.co.uk";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyStatsSnapshot {
    pub running: bool,
    pub mode: String, // "MTPROTO" | "SOCKS5"
    pub host: String,
    pub port: u16,
    pub uptime_sec: u64,
    pub uplink_label: String,
    pub tx_bytes: u64,
    pub rx_bytes: u64,
    pub tx_rate_bps: u64,
    pub rx_rate_bps: u64,
    pub active_conns: u64,
    pub total_conns: u64,
    pub bad_conns: u64,
    pub ws_errors: u64,
    pub tls_failures: u64,
    pub quota_429_hits: u64,
    pub pool_hits: u64,
    pub pool_misses: u64,
    pub warm_ready: u64,
    pub warm_target: u64,
    pub warm_inflight: u64,
    pub active_edge_domain: String,
    pub healthy_domains_count: u64,
    pub total_domains_count: u64,
    pub balancer_min_rtt_ms: Option<u64>,
    pub balancer_median_rtt_ms: Option<u64>,
    pub jitter_ms: u64,
    pub success_rate: u8,
    pub sqi: u8,
    pub mos_score: f64,
    pub link: String,
    pub last_error: Option<String>,
    pub autopilot_mode: i32,
    pub plane_network_online: bool,
    pub plane_chats_ok: bool,
    pub plane_media_ok: bool,
    pub emergency_rescue_applied: bool,
    pub emergency_rescue_reason: String,
    pub emergency_rescue_recovered: bool,
    pub auto_calibration: Value,
    pub sli: Value,
    pub warm_pool: Value,
    pub balancer: Value,
    pub tls_observability: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiagnosticStepResult {
    pub id: String,
    pub label: String,
    pub ok: bool,
    pub latency_ms: Option<u64>,
    pub detail: String,
}

pub struct ProxyEngineController {
    running: AtomicBool,
    active_mode: Mutex<String>,
    active_port: Mutex<u16>,
    active_host: Mutex<String>,
    started_at: Mutex<Option<Instant>>,
    last_error: Mutex<Option<String>>,
    profile_generation: AtomicU64,
    rate_tracker: Mutex<RateTracker>,
}

struct RateTracker {
    prev_tx: u64,
    prev_rx: u64,
    last_sample: Instant,
    tx_rate_bps: u64,
    rx_rate_bps: u64,
}

impl Default for RateTracker {
    fn default() -> Self {
        Self {
            prev_tx: 0,
            prev_rx: 0,
            last_sample: Instant::now(),
            tx_rate_bps: 0,
            rx_rate_bps: 0,
        }
    }
}

impl ProxyEngineController {
    pub fn new(cache_dir: &Path) -> Self {
        // Wire native mirrlyengine logs cleanly into our timestamped ring buffer.
        // SAFETY: `native_engine_log_callback` matches mirrlyengine's extern "C" callback signature.
        unsafe {
            mirrlyengine::SetLogCallback(Some(logs::native_engine_log_callback), std::ptr::null_mut());
        }
        let _ = std::fs::create_dir_all(cache_dir);
        if let Ok(c_dir) = CString::new(cache_dir.to_string_lossy().as_ref()) {
            // SAFETY: c_dir is a valid NUL-terminated UTF-8 CString.
            unsafe {
                mirrlyengine::SetCfProxyCacheDir(c_dir.as_ptr());
            }
        }
        mirrlyengine::SetMaxSocketBufferCeiling(4 * 1024 * 1024);
        Self {
            running: AtomicBool::new(false),
            active_mode: Mutex::new("MTPROTO".to_owned()),
            active_port: Mutex::new(10443),
            active_host: Mutex::new("127.0.0.1".to_owned()),
            started_at: Mutex::new(None),
            last_error: Mutex::new(None),
            profile_generation: AtomicU64::new(1),
            rate_tracker: Mutex::new(RateTracker::default()),
        }
    }

    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::Acquire)
    }

    pub fn apply_config(&self, cfg: &DesktopConfig, is_cold_start: bool) {
        let generation = self.profile_generation.fetch_add(1, Ordering::AcqRel) + 1;
        // Inform mirrlyengine this is an AC-powered unmetered Windows desktop host.
        let profile_json = serde_json::json!({
            "schema_version": 1,
            "generation": generation,
            "validated": true,
            "suspended": false,
            "metered": false,
            "roaming": false,
            "congested": false,
            "transport": "wifi",
            "cellular": false,
            "wifi": true,
            "estimated_down_kbps": 250_000,
            "estimated_up_kbps": 150_000,
            "screen_on": true,
            "power_save_mode": false,
            "power_mode": "normal"
        })
        .to_string();
        if let Ok(c_prof) = CString::new(profile_json) {
            // SAFETY: NUL-terminated JSON pointer valid for call.
            unsafe {
                mirrlyengine::SetNetworkProfileJson(c_prof.as_ptr());
            }
        }
        mirrlyengine::SetNetworkProfile(0); // desktop / non-mobile
        mirrlyengine::SetScreenState(1, 0);
        // Single-Authority: push Auto-Pilot mode before listeners start so manual settings are honored.
        let ap_mode = cfg.auto_pilot_mode.clamp(0, 2);
        mirrlyengine::SetAutoPilotMode(ap_mode);
        mirrlyengine::SetIpv6OnlyNetwork(i32::from(cfg.ipv6_only_network));

        // When Full Auto (1) is active on live updates, keep calibrated transport/DPI/pool knobs owned by mirrlyengine.
        let push_manual_knobs = is_cold_start || ap_mode != 1;
        if push_manual_knobs {
            mirrlyengine::SetTcpNoDelay(i32::from(cfg.tcp_no_delay));
            mirrlyengine::SetDialThrottlingEnabled(i32::from(cfg.dial_throttling));
            mirrlyengine::SetTcpMss(cfg.tcp_mss_bytes);
            mirrlyengine::SetZombiePoolMaxAgeSecs(cfg.zombie_pool_max_age_secs.clamp(10, 300));
            if let Ok(c_doh) = CString::new(cfg.doh_mode.trim()) {
                // SAFETY: NUL-terminated DoH mode string valid for duration of call.
                unsafe {
                    mirrlyengine::SetDohMode(c_doh.as_ptr());
                }
            }

            let (standby, buf_size) = match cfg.speed_preset.as_str() {
                "ECO" => (1, 131_072),
                "BALANCED" => (2, 262_144),
                "TURBO" => (3, 524_288),
                "ULTRA" => (4, 1_048_576),
                _ => (cfg.mtproto_standby_per_slot.clamp(1, 4), cfg.buffer_size_bytes.max(0)),
            };
            mirrlyengine::SetMtprotoStandbyPerActiveSlot(standby);
            mirrlyengine::SetPoolSize(standby);
            mirrlyengine::SetSocketBufferSizes(buf_size, buf_size);

            // Upstream TLS / DPI settings (distinct from local MTProto Fake-TLS ee/dd secret)
            mirrlyengine::SetTlsEnabled(i32::from(cfg.upstream_tls_enabled));
            mirrlyengine::SetTlsRecordPaddingEnabled(i32::from(cfg.tls_record_padding));
            mirrlyengine::SetTlsClientHelloSplitEnabled(i32::from(cfg.tls_client_hello_split));
            mirrlyengine::SetTlsSplitAllDomainsEnabled(i32::from(cfg.tls_split_all_domains));
            mirrlyengine::SetWsHttpFallbackEnabled(i32::from(cfg.ws_http_fallback));
            if let Ok(c_split_mode) = CString::new(cfg.tls_split_mode.trim()) {
                // SAFETY: NUL-terminated split mode string valid for duration of call.
                unsafe {
                    mirrlyengine::SetTlsSplitOptions(
                        c_split_mode.as_ptr(),
                        cfg.tls_split_delay_ms.clamp(0, 100),
                        i32::from(cfg.tls_record_fragment),
                    );
                }
            }
            if let Ok(c_fp) = CString::new(cfg.tls_fingerprint_profile.as_str()) {
                // SAFETY: NUL-terminated profile string.
                unsafe {
                    mirrlyengine::SetTlsFingerprintProfile(c_fp.as_ptr());
                }
            }

            // Media Rescue
            mirrlyengine::SetMediaGatewayMode(cfg.media_gateway_mode);
            mirrlyengine::SetSocks5SafeMediaHandshakeEnabled(i32::from(cfg.socks5_safe_media_handshake));
            mirrlyengine::SetMediaCdnStripeEnabled(i32::from(cfg.media_cdn_stripe));

            // Flowseal per-DC pinning
            mirrlyengine::SetFlowsealPerDcEnabled(i32::from(cfg.flowseal_per_dc_enabled));
            mirrlyengine::ClearFlowsealDcDomains();
            for (&dc_id, domain) in &cfg.flowseal_dc_domains {
                let trimmed = domain.trim();
                if !trimmed.is_empty() && (1..=5).contains(&dc_id) {
                    if let Ok(c_dom) = CString::new(trimmed) {
                        // SAFETY: valid CString for duration of call.
                        unsafe {
                            mirrlyengine::SetFlowsealDcDomain(i32::from(dc_id), -1, c_dom.as_ptr());
                        }
                    }
                }
            }

            // SOCKS5 uplink & optimistic 0-RTT
            mirrlyengine::SetSocks5Optimistic(i32::from(cfg.socks5_optimistic));
            mirrlyengine::SetSocks5UplinkMode(cfg.socks5_uplink_mode);
        }

        if let (Ok(u), Ok(p)) = (
            CString::new(cfg.socks5_username.trim()),
            CString::new(cfg.socks5_password.trim()),
        ) {
            // SAFETY: both strings are valid CStrings.
            unsafe {
                mirrlyengine::SetSocks5Auth(u.as_ptr(), p.as_ptr());
            }
        }

        // Uplink worker vs Flowseal Anycast CDN
        let is_socks5 = cfg.proxy_mode.eq_ignore_ascii_case("SOCKS5");
        let worker_domain = if is_socks5 {
            if cfg.socks5_uplink_mode == 1 {
                String::new()
            } else {
                cfg.effective_worker_domain()
            }
        } else if cfg.use_worker_mtproto {
            cfg.effective_worker_domain()
        } else {
            String::new()
        };

        if let Ok(c_dom) = CString::new(worker_domain.as_str()) {
            // SAFETY: valid CString.
            unsafe {
                mirrlyengine::SetCfProxyConfig(i32::from(cfg.cf_proxy_enabled), c_dom.as_ptr());
            }
        }

        // MTProto secret
        let raw_secret = clean_hex_32(&cfg.secret_hex);
        let native_secret = if cfg.tls_enabled && !cfg.fake_tls_domain.trim().is_empty() {
            cfg.formatted_mtproto_secret()
        } else {
            raw_secret
        };
        if let Ok(c_sec) = CString::new(native_secret.as_str()) {
            // SAFETY: valid CString.
            unsafe {
                mirrlyengine::SetSecret(c_sec.as_ptr());
            }
        }
    }

    pub fn start(&self, cfg: &DesktopConfig) -> Result<ProxyStatsSnapshot, String> {
        self.stop();
        self.apply_config(cfg, true);

        let host = cfg.bind_host();
        let is_socks5 = cfg.proxy_mode.eq_ignore_ascii_case("SOCKS5");
        let verbose = i32::from(cfg.system.verbose_logs);

        if let Ok(mut rt) = self.rate_tracker.lock() {
            *rt = RateTracker::default();
        }

        let code = if is_socks5 {
            let port = pick_available_port(host, cfg.socks5_port);
            if cfg.socks5_port != 0 && port != cfg.socks5_port {
                logs::log_info(
                    "ProxyEngine",
                    &format!("Requested SOCKS5 port {} was busy; bound {port} instead", cfg.socks5_port),
                );
            }
            let c_host = CString::new(host).map_err(|e| e.to_string())?;
            logs::log_info(
                "ProxyEngine",
                &format!(
                    "Starting local SOCKS5 proxy on {host}:{port} (uplink={})",
                    if cfg.socks5_uplink_mode == 1 {
                        "Flowseal Anycast CDN"
                    } else {
                        "Cloudflare Worker WSS"
                    }
                ),
            );
            // SAFETY: c_host points to valid NUL-terminated string.
            let rc = unsafe { mirrlyengine::StartSocks5Proxy(c_host.as_ptr(), i32::from(port), verbose) };
            if rc == 0 {
                let bound_port = u16::try_from(mirrlyengine::GetSocks5ListenPort()).unwrap_or(port);
                *self.active_mode.lock().expect("mode") = "SOCKS5".to_owned();
                *self.active_port.lock().expect("port") = bound_port;
                *self.active_host.lock().expect("host") = host.to_owned();
            }
            rc
        } else {
            let port = pick_available_port(host, cfg.mtproto_port);
            if cfg.mtproto_port != 0 && port != cfg.mtproto_port {
                logs::log_info(
                    "ProxyEngine",
                    &format!("Requested MTProto port {} was busy; bound {port} instead", cfg.mtproto_port),
                );
            }
            let c_host = CString::new(host).map_err(|e| e.to_string())?;
            let c_dcs = CString::new(DEFAULT_DC_IPS).map_err(|e| e.to_string())?;
            let secret = if cfg.tls_enabled && !cfg.fake_tls_domain.trim().is_empty() {
                cfg.formatted_mtproto_secret()
            } else {
                clean_hex_32(&cfg.secret_hex)
            };
            let c_sec = CString::new(secret).map_err(|e| e.to_string())?;
            logs::log_info(
                "ProxyEngine",
                &format!(
                    "Starting local MTProto proxy on {host}:{port} (uplink={})",
                    if cfg.use_worker_mtproto {
                        "Cloudflare Worker WSS"
                    } else {
                        "Flowseal Anycast CDN"
                    }
                ),
            );
            // SAFETY: all string arguments are valid NUL-terminated UTF-8 CStrings.
            let rc = unsafe {
                mirrlyengine::StartProxy(
                    c_host.as_ptr(),
                    i32::from(port),
                    c_dcs.as_ptr(),
                    c_sec.as_ptr(),
                    verbose,
                )
            };
            if rc == 0 {
                let bound_port = u16::try_from(mirrlyengine::GetMtprotoListenPort()).unwrap_or(port);
                *self.active_mode.lock().expect("mode") = "MTPROTO".to_owned();
                *self.active_port.lock().expect("port") = bound_port;
                *self.active_host.lock().expect("host") = host.to_owned();
            }
            rc
        };

        if code == 0 {
            self.running.store(true, Ordering::Release);
            *self.started_at.lock().expect("started_at") = Some(Instant::now());
            *self.last_error.lock().expect("err") = None;
            mirrlyengine::WarmupWsPool();
            Ok(self.snapshot(cfg))
        } else {
            let detail = take_c_string(mirrlyengine::GetLastStartError())
                .filter(|s| !s.trim().is_empty())
                .unwrap_or_else(|| format!("Engine start failed with error code {code}"));
            *self.last_error.lock().expect("err") = Some(detail.clone());
            self.running.store(false, Ordering::Release);
            logs::log_error("ProxyEngine", &detail);
            Err(detail)
        }
    }

    pub fn stop(&self) {
        if self.running.swap(false, Ordering::AcqRel) {
            logs::log_info("ProxyEngine", "Stopping native proxy engine");
            let _ = mirrlyengine::StopProxy();
            let _ = mirrlyengine::StopMtprotoProxy();
            let _ = mirrlyengine::StopSocks5Proxy();
            mirrlyengine::EmergencyKillAllSockets();
            *self.started_at.lock().expect("started_at") = None;
        }
    }

    pub fn warm_pool(&self) {
        if self.is_running() {
            mirrlyengine::WarmupWsPool();
        }
    }

    pub fn reset_sockets(&self) {
        if self.is_running() {
            mirrlyengine::ResetNetworkSockets();
        }
    }

    pub fn start_auto_calibration(
        &self,
        cfg: &DesktopConfig,
        force_recalibrate: bool,
        timeout_ms: i32,
    ) -> i32 {
        mirrlyengine::SetAutoPilotMode(1);
        let local_mode = if cfg.proxy_mode.eq_ignore_ascii_case("SOCKS5") {
            "socks5"
        } else {
            "mtproto"
        };
        let Ok(c_key) = CString::new("desktop_default") else {
            return -1;
        };
        let Ok(c_mode) = CString::new(local_mode) else {
            return -1;
        };
        // SAFETY: valid NUL-terminated CStrings for duration of call.
        unsafe {
            mirrlyengine::StartAutoCalibration(
                c_key.as_ptr(),
                c_mode.as_ptr(),
                i32::from(force_recalibrate),
                timeout_ms,
            )
        }
    }

    pub fn cancel_auto_calibration(&self) {
        mirrlyengine::CancelAutoCalibration();
    }

    pub fn reset_auto_calibration_cache(&self) {
        mirrlyengine::CancelAutoCalibration();
        mirrlyengine::ResetAutoCalibrationCache();
    }

    pub fn get_auto_calibration_status(&self) -> Value {
        parse_native_json(mirrlyengine::GetAutoCalibrationStatusJson())
    }

    pub fn get_engine_settings_json(&self) -> Value {
        parse_native_json(mirrlyengine::GetEngineSettingsJson())
    }

    pub fn ping_host(&self, host: &str, port: u16, timeout_ms: i32) -> i32 {
        let Ok(c_host) = CString::new(host.trim()) else {
            return -1;
        };
        // SAFETY: valid NUL-terminated CString, returned pointer freed by take_c_string.
        let raw = unsafe { mirrlyengine::PingHost(c_host.as_ptr(), i32::from(port), timeout_ms) };
        let Some(json_str) = take_c_string(raw) else {
            return -1;
        };
        let Ok(val) = serde_json::from_str::<Value>(&json_str) else {
            return -1;
        };
        if val.get("success").and_then(|v| v.as_bool()) == Some(true) {
            val.get("rtt_ms").and_then(|v| v.as_i64()).unwrap_or(-1) as i32
        } else {
            -1
        }
    }

    pub fn ping_worker(&self, domain: &str, timeout_ms: i32) -> i32 {
        let target = domain.trim();
        let effective = if target.is_empty() {
            FLOWSEAL_DEFAULT_TEST_DOMAIN
        } else {
            target
        };
        let Ok(c_dom) = CString::new(effective) else {
            return -1;
        };
        // SAFETY: valid NUL-terminated CString, returned pointer freed by take_c_string.
        let raw = unsafe { mirrlyengine::PingWorker(c_dom.as_ptr(), timeout_ms) };
        let Some(json_str) = take_c_string(raw) else {
            return -1;
        };
        let Ok(val) = serde_json::from_str::<Value>(&json_str) else {
            return -1;
        };
        val.get("rtt_ms").and_then(|v| v.as_i64()).unwrap_or(-1) as i32
    }

    pub fn probe_transport(&self, mode: &str, domain: &str, timeout_ms: i32) -> Value {
        let mode_int: c_int = if mode.eq_ignore_ascii_case("SOCKS5") { 1 } else { 0 };
        let Ok(c_dom) = CString::new(domain.trim()) else {
            return serde_json::json!({ "ok": false, "error": "invalid domain" });
        };
        // SAFETY: valid NUL-terminated CString, returned pointer freed inside take_c_string.
        let raw = unsafe {
            mirrlyengine::ProbeTransportHealth(mode_int, c_dom.as_ptr(), timeout_ms)
        };
        take_c_string(raw)
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_else(|| serde_json::json!({ "ok": false }))
    }

    pub fn run_full_diagnostics(&self, cfg: &DesktopConfig) -> Vec<DiagnosticStepResult> {
        let mut results = Vec::new();
        let lang = cfg.appearance.language.to_ascii_lowercase();
        let tr = |ru: &str, en: &str, fa: &str| -> String {
            match lang.as_str() {
                "en" => en.to_owned(),
                "fa" => fa.to_owned(),
                _ => ru.to_owned(),
            }
        };

        // 1. Check port availability / active loopback listener
        let port = if cfg.proxy_mode.eq_ignore_ascii_case("SOCKS5") {
            cfg.socks5_port
        } else {
            cfg.mtproto_port
        };
        let loopback_check = if self.is_running() {
            let t0 = Instant::now();
            match TcpStream::connect_timeout(
                &format!("127.0.0.1:{port}").parse().expect("valid loopback"),
                Duration::from_millis(800),
            ) {
                Ok(_) => DiagnosticStepResult {
                    id: "loopback".to_owned(),
                    label: tr("Локальный сокет", "Local Loopback Listener", "سوکت محلی"),
                    ok: true,
                    latency_ms: Some(t0.elapsed().as_millis() as u64),
                    detail: format!(
                        "127.0.0.1:{port} · {}",
                        tr("принимает подключения", "accepting connections", "آماده پذیرش اتصال")
                    ),
                },
                Err(e) => DiagnosticStepResult {
                    id: "loopback".to_owned(),
                    label: tr("Локальный сокет", "Local Loopback Listener", "سوکت محلی"),
                    ok: false,
                    latency_ms: None,
                    detail: e.to_string(),
                },
            }
        } else {
            match TcpListener::bind(("127.0.0.1", port)) {
                Ok(_) => DiagnosticStepResult {
                    id: "loopback".to_owned(),
                    label: tr("Локальный порт", "Local Port Availability", "پورت محلی"),
                    ok: true,
                    latency_ms: Some(0),
                    detail: format!(
                        "127.0.0.1:{port} · {}",
                        tr("свободен и готов", "free and ready", "آزاد و آماده")
                    ),
                },
                Err(e) => DiagnosticStepResult {
                    id: "loopback".to_owned(),
                    label: tr("Локальный порт", "Local Port Availability", "پورت محلی"),
                    ok: false,
                    latency_ms: None,
                    detail: format!(
                        "{} {port}: {e}",
                        tr("Порт занят", "Port busy", "پورت اشغال است")
                    ),
                },
            }
        };
        results.push(loopback_check);

        // 2. Cloudflare Edge Anycast reachability (TCP 443)
        let edge_rtt = self.ping_host("1.1.1.1", 443, 3500);
        results.push(DiagnosticStepResult {
            id: "cloudflare_edge".to_owned(),
            label: tr(
                "Узел Cloudflare Anycast · 443",
                "Cloudflare Anycast Edge · 443",
                "گره Cloudflare Anycast · 443",
            ),
            ok: edge_rtt >= 0,
            latency_ms: (edge_rtt >= 0).then_some(edge_rtt as u64),
            detail: if edge_rtt >= 0 {
                format!(
                    "{} · {edge_rtt} ms",
                    tr("TLS-узел доступен", "TLS edge reachable", "گره TLS در دسترس است")
                )
            } else {
                tr(
                    "Таймаут TCP 443 до 1.1.1.1",
                    "TCP 443 to 1.1.1.1 timed out",
                    "اتصال TCP 443 به 1.1.1.1 منقضی شد",
                )
            },
        });

        // 3. Flowseal CDN WSS Probe
        let flowseal_probe = self.probe_transport(&cfg.proxy_mode, "", 5000);
        let flowseal_ok = flowseal_probe
            .get("ok")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let flowseal_ms = flowseal_probe
            .get("latency_ms")
            .or_else(|| flowseal_probe.get("rtt_ms"))
            .and_then(Value::as_u64);
        let worker_fallback_rtt = self.ping_worker(FLOWSEAL_DEFAULT_TEST_DOMAIN, 4500);
        results.push(DiagnosticStepResult {
            id: "flowseal_cdn".to_owned(),
            label: tr(
                "Flowseal Anycast CDN · WSS",
                "Flowseal Anycast CDN · WSS",
                "شبکه Flowseal Anycast · WSS",
            ),
            ok: flowseal_ok || worker_fallback_rtt >= 0,
            latency_ms: flowseal_ms.or_else(|| (worker_fallback_rtt >= 0).then_some(worker_fallback_rtt as u64)),
            detail: if flowseal_ok {
                tr(
                    "Рукопожатие WSS и проверка узла пройдены",
                    "WSS handshake & edge health check passed",
                    "دست‌دهی WSS و سلامت گره تأیید شد",
                )
            } else if worker_fallback_rtt >= 0 {
                format!(
                    "{} · {worker_fallback_rtt} ms",
                    tr("Anycast CDN доступен", "Anycast CDN reachable", "شبکه Anycast در دسترس است")
                )
            } else {
                tr(
                    "Проверка Flowseal не пройдена",
                    "Flowseal probe failed",
                    "بررسی Flowseal ناموفق بود",
                )
            },
        });

        // 4. Personal Cloudflare Worker if configured
        let user_worker = cfg.effective_worker_domain();
        if !user_worker.is_empty() {
            let rtt = self.ping_worker(&user_worker, 5000);
            results.push(DiagnosticStepResult {
                id: "personal_worker".to_owned(),
                label: format!("{} · {user_worker}", tr("Воркер", "Worker", "ورکر")),
                ok: rtt >= 0,
                latency_ms: (rtt >= 0).then_some(rtt as u64),
                detail: if rtt >= 0 {
                    format!(
                        "{} · {rtt} ms",
                        tr("Ответ воркера", "Worker responded", "پاسخ ورکر")
                    )
                } else {
                    tr(
                        "Воркер не отвечает или заблокирован",
                        "Worker ping timed out or blocked",
                        "پینگ ورکر منقضی یا مسدود شد",
                    )
                },
            });
        }

        // 5. Telegram DC2 reachability over configured uplink
        let dc2_probe = self.ping_host("149.154.167.51", 443, 3500);
        results.push(DiagnosticStepResult {
            id: "telegram_dc".to_owned(),
            label: tr(
                "Telegram DC2 · прямой путь",
                "Telegram DC2 · Direct",
                "تلگرام DC2 · مسیر مستقیم",
            ),
            ok: dc2_probe >= 0,
            latency_ms: (dc2_probe >= 0).then_some(dc2_probe as u64),
            detail: if dc2_probe >= 0 {
                format!(
                    "{} · {dc2_probe} ms",
                    tr("Прямой отклик", "Direct path", "مسیر مستقیم")
                )
            } else {
                tr(
                    "Прямой доступ к DC2 заблокирован · используется прокси",
                    "Direct DC2 blocked · proxy bypass active",
                    "مسیر مستقیم DC2 مسدود است · پروکسی فعال است",
                )
            },
        });

        // 6. Windows UWP / Unigram AppContainer loopback check
        let uwp = mirrly_uwp::inspect_unigram_loopback();
        let (uwp_ok, uwp_label, uwp_detail) = if uwp.apps.is_empty() {
            (
                true,
                tr("Unigram · UWP", "Unigram · UWP", "Unigram · UWP"),
                tr(
                    "Пакет Unigram UWP не установлен",
                    "Unigram MSIX package not detected",
                    "بسته Unigram UWP نصب نشده است",
                ),
            )
        } else if !uwp.needs_fix {
            (
                true,
                tr("Unigram UWP Loopback", "Unigram UWP Loopback", "دسترسی محلی Unigram UWP"),
                tr(
                    &format!("Доступ к localhost разрешён · {}", uwp.apps.len()),
                    &format!("Loopback allowed · {} packages", uwp.apps.len()),
                    &format!("دسترسی به localhost مجاز است · {}", uwp.apps.len()),
                ),
            )
        } else {
            let blocked: Vec<String> = uwp
                .apps
                .iter()
                .filter(|a| !a.exempt)
                .map(|a| a.package_family.clone())
                .collect();
            (
                false,
                tr("Unigram UWP Loopback", "Unigram UWP Loopback", "دسترسی محلی Unigram UWP"),
                tr(
                    &format!(
                        "Windows AppContainer блокирует доступ Unigram к 127.0.0.1 · {}. Нажмите кнопку разрешения ниже",
                        blocked.join(", ")
                    ),
                    &format!(
                        "Windows AppContainer blocks Unigram localhost access · {}. Use the grant button below",
                        blocked.join(", ")
                    ),
                    &format!(
                        "سندباکس AppContainer دسترسی Unigram به 127.0.0.1 را مسدود کرده است · {}. دکمه مجوز زیر را بزنید",
                        blocked.join(", ")
                    ),
                ),
            )
        };
        results.push(DiagnosticStepResult {
            id: "unigram_loopback".to_owned(),
            label: uwp_label,
            ok: uwp_ok,
            latency_ms: Some(0),
            detail: uwp_detail,
        });

        results
    }

    pub fn snapshot(&self, cfg: &DesktopConfig) -> ProxyStatsSnapshot {
        let running = self.is_running();
        let mode = self.active_mode.lock().expect("mode").clone();
        let port = *self.active_port.lock().expect("port");
        let host = self.active_host.lock().expect("host").clone();
        let uptime_sec = self
            .started_at
            .lock()
            .expect("started_at")
            .map(|t| t.elapsed().as_secs())
            .unwrap_or(0);
        let last_error = self.last_error.lock().expect("err").clone();

        let sli = parse_native_json(mirrlyengine::GetUsefulRxSliJson());
        let warm_pool = parse_native_json(mirrlyengine::GetWarmPoolStatusJson());
        let balancer = parse_native_json(mirrlyengine::GetDomainBalancerStatusJson());
        let tls_obs = parse_native_json(mirrlyengine::GetTlsObservabilityStatusJson());
        let stats_raw = parse_native_json(mirrlyengine::GetStatsJson());
        let auto_calibration = parse_native_json(mirrlyengine::GetAutoCalibrationStatusJson());

        let autopilot_mode = stats_raw
            .get("autopilot_mode")
            .and_then(Value::as_i64)
            .map(|v| v as i32)
            .unwrap_or_else(|| mirrlyengine::GetAutoPilotMode().clamp(0, 2));
        let plane_network_online = stats_raw
            .get("plane_network_online")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let plane_chats_ok = stats_raw
            .get("plane_chats_ok")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let plane_media_ok = stats_raw
            .get("plane_media_ok")
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let emergency_rescue_applied = stats_raw
            .get("emergency_rescue_applied")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let emergency_rescue_reason = stats_raw
            .get("emergency_rescue_reason")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let emergency_rescue_recovered = stats_raw
            .get("emergency_rescue_recovered")
            .and_then(Value::as_bool)
            .unwrap_or(false);

        let tx_bytes = sli.get("tx_bytes").and_then(Value::as_u64).unwrap_or(0);
        let rx_bytes = sli.get("rx_bytes").and_then(Value::as_u64).unwrap_or(0);

        let (tx_rate_bps, rx_rate_bps) = if running {
            let mut rt = self.rate_tracker.lock().expect("rate tracker");
            let dt = rt.last_sample.elapsed().as_secs_f64();
            if dt >= 0.25 {
                rt.tx_rate_bps = (((tx_bytes.saturating_sub(rt.prev_tx)) as f64) / dt) as u64;
                rt.rx_rate_bps = (((rx_bytes.saturating_sub(rt.prev_rx)) as f64) / dt) as u64;
                rt.prev_tx = tx_bytes;
                rt.prev_rx = rx_bytes;
                rt.last_sample = Instant::now();
            }
            (rt.tx_rate_bps, rt.rx_rate_bps)
        } else {
            (0, 0)
        };

        let active_conns = sli.get("active_conns").and_then(Value::as_u64).unwrap_or(0);
        let total_conns = sli.get("connections_total").and_then(Value::as_u64).unwrap_or(0);
        let bad_conns = sli.get("connections_bad").and_then(Value::as_u64).unwrap_or(0);
        let ws_errors = sli.get("ws_errors").and_then(Value::as_u64).unwrap_or(0);
        let tls_failures = sli.get("tls_failures").and_then(Value::as_u64).unwrap_or(0);
        let quota_429 = sli.get("mtproto_429_hits").and_then(Value::as_u64).unwrap_or(0)
            + sli.get("socks5_429_hits").and_then(Value::as_u64).unwrap_or(0);
        let pool_hits = sli.get("pool_hits").and_then(Value::as_u64).unwrap_or(0);
        let pool_misses = sli.get("pool_misses").and_then(Value::as_u64).unwrap_or(0);
        let warm_ready = sli.get("warm_ready").and_then(Value::as_u64).unwrap_or(0);
        let warm_target = sli.get("warm_target").and_then(Value::as_u64).unwrap_or(0);
        let warm_inflight = sli.get("warm_inflight").and_then(Value::as_u64).unwrap_or(0);
        let active_edge_domain = sli
            .get("balancer_active_domain")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let healthy_domains = sli
            .get("balancer_healthy_domains")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let total_domains = sli
            .get("balancer_total_domains")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let min_rtt = sli.get("balancer_min_rtt_ms").and_then(Value::as_u64);
        let median_rtt = sli.get("balancer_median_rtt_ms").and_then(Value::as_u64);

        let success_cnt = sli
            .get("balancer_useful_success_count")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let fail_cnt = sli
            .get("balancer_failure_count")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        let jitter_ms = match (min_rtt, median_rtt) {
            (Some(min_r), Some(med_r)) => med_r.saturating_sub(min_r),
            _ => 0,
        };
        let success_rate: u8 = if !running {
            0
        } else if success_cnt + fail_cnt == 0 {
            if warm_ready > 0 || healthy_domains > 0 { 100 } else { 95 }
        } else {
            (((success_cnt as f64) / ((success_cnt + fail_cnt) as f64)) * 100.0).clamp(0.0, 100.0) as u8
        };
        let sqi: u8 = if !running {
            0
        } else if success_cnt + fail_cnt == 0 {
            if warm_ready > 0 || healthy_domains > 0 { 92 } else { 78 }
        } else {
            let ratio = (success_cnt as f64) / ((success_cnt + fail_cnt) as f64);
            (ratio * 100.0).clamp(15.0, 99.0) as u8
        };
        let mos_score = if !running {
            0.0
        } else {
            let rtt = median_rtt.unwrap_or(65) as f64;
            let penalty = (rtt / 250.0).min(1.5) + if fail_cnt > success_cnt { 0.8 } else { 0.0 };
            (4.45 - penalty).clamp(1.8, 4.45)
        };

        let is_socks5 = mode == "SOCKS5";
        let worker_dom = cfg.effective_worker_domain();
        let uplink_label = if is_socks5 {
            if cfg.socks5_uplink_mode == 1 || worker_dom.is_empty() {
                "Anycast CDN Flowseal".to_owned()
            } else {
                format!("Worker · {worker_dom}")
            }
        } else if cfg.use_worker_mtproto && !worker_dom.is_empty() {
            format!("Worker · {worker_dom}")
        } else {
            "Anycast CDN Flowseal".to_owned()
        };

        let link = if is_socks5 {
            if running && port > 0 {
                cfg.socks5_link_for_port(port)
            } else {
                cfg.socks5_link()
            }
        } else if running && port > 0 {
            cfg.mtproto_link_for_port(port)
        } else {
            cfg.mtproto_link()
        };

        ProxyStatsSnapshot {
            running,
            mode,
            host,
            port,
            uptime_sec,
            uplink_label,
            tx_bytes,
            rx_bytes,
            tx_rate_bps,
            rx_rate_bps,
            active_conns,
            total_conns,
            bad_conns,
            ws_errors,
            tls_failures,
            quota_429_hits: quota_429,
            pool_hits,
            pool_misses,
            warm_ready,
            warm_target,
            warm_inflight,
            active_edge_domain,
            healthy_domains_count: healthy_domains,
            total_domains_count: total_domains,
            balancer_min_rtt_ms: min_rtt,
            balancer_median_rtt_ms: median_rtt,
            jitter_ms,
            success_rate,
            sqi,
            mos_score,
            link,
            last_error,
            autopilot_mode,
            plane_network_online,
            plane_chats_ok,
            plane_media_ok,
            emergency_rescue_applied,
            emergency_rescue_reason,
            emergency_rescue_recovered,
            auto_calibration,
            sli,
            warm_pool,
            balancer,
            tls_observability: tls_obs,
        }
    }
}

fn pick_available_port(host: &str, preferred: u16) -> u16 {
    if preferred == 0 {
        return 0;
    }
    for offset in 0..=25_u16 {
        let Some(candidate) = preferred.checked_add(offset) else {
            break;
        };
        if std::net::TcpListener::bind((host, candidate)).is_ok() {
            return candidate;
        }
    }
    0
}

fn take_c_string(ptr: *mut c_char) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: mirrlyengine allocated ptr via CString::into_raw; FreeString reclaims it once.
    let s = unsafe { CStr::from_ptr(ptr) }.to_string_lossy().into_owned();
    // SAFETY: valid mirrlyengine pointer freed cleanly via matching FreeString.
    unsafe {
        mirrlyengine::FreeString(ptr);
    }
    Some(s)
}

fn parse_native_json(ptr: *mut c_char) -> Value {
    take_c_string(ptr)
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_else(|| Value::Object(Default::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Sends real Telegram MTProto Fake-TLS (`ee`) + Obfuscated2 `req_pq_multi`
    /// through Flowseal Anycast CDN MTProto proxy and SOCKS5 proxy.
    #[test]
    #[ignore = "Requires live internet / Cloudflare Flowseal Anycast CDN access"]
    fn live_flowseal_mtproto_and_socks5_telegram_roundtrip() {
        use aes::Aes256;
        use ctr::{
            Ctr128BE,
            cipher::{KeyIvInit, StreamCipher},
        };
        use ring::hmac as ring_hmac;
        use sha2::{Digest, Sha256};
        use std::io::{Read, Write};
        use std::net::TcpStream;
        use std::time::{Duration, SystemTime, UNIX_EPOCH};

        type Aes256Ctr = Ctr128BE<Aes256>;

        let cache = std::env::temp_dir().join(format!("mirrly-e2e-{}", uuid::Uuid::new_v4()));
        let ctrl = ProxyEngineController::new(&cache);

        let mut cfg = DesktopConfig::default();
        cfg.allow_lan_proxy = false;
        cfg.mtproto_port = 0;
        cfg.socks5_port = 0;
        cfg.proxy_mode = "MTPROTO".to_owned();
        cfg.active_mode = "MTPROTO".to_owned();
        cfg.use_worker_mtproto = false;
        cfg.tls_client_hello_split = false;
        cfg.tls_record_padding = false;
        cfg.cf_proxy_enabled = true;
        cfg.tls_enabled = true;
        cfg.fake_tls_domain = "www.google.com".to_owned();
        cfg.secret_hex = "0123456789abcdef0123456789abcdef".to_owned();
        cfg.system.verbose_logs = true;

        println!("Probe MTProto: {}", ctrl.probe_transport("MTPROTO", "pclead.co.uk", 5000));
        println!("Probe SOCKS5: {}", ctrl.probe_transport("SOCKS5", "pclead.co.uk", 5000));

        let mt_snap = ctrl.start(&cfg).expect("start MTProto Flowseal");
        assert!(mt_snap.running && mt_snap.port > 0, "MTProto failed to bind");
        println!("MTProto listening on 127.0.0.1:{} ({})", mt_snap.port, mt_snap.uplink_label);
        std::thread::sleep(Duration::from_millis(2200));

        let secret_bytes: Vec<u8> = (0..16)
            .map(|i| u8::from_str_radix(&cfg.secret_hex[i * 2..i * 2 + 2], 16).unwrap())
            .collect();

        // Build Fake-TLS ClientHello with HMAC timestamp
        let now_secs = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_secs() as u32;
        let mut session_id = [0u8; 32];
        getrandom::getrandom(&mut session_id).unwrap();

        let mut ch = Vec::new();
        // Record header (len filled later)
        ch.extend_from_slice(&[0x16, 0x03, 0x01, 0x00, 0x00]);
        // Handshake ClientHello + 3-byte len filled later
        ch.extend_from_slice(&[0x01, 0x00, 0x00, 0x00]);
        ch.extend_from_slice(&[0x03, 0x03]);
        ch.extend_from_slice(&[0u8; 32]); // client_random [11..43] zeroed for HMAC
        ch.push(32); // session_id len
        ch.extend_from_slice(&session_id);
        ch.extend_from_slice(&[0x00, 0x02, 0x13, 0x01, 0x01, 0x00]);
        let rec_len = (ch.len() - 5) as u16;
        let hs_len = (ch.len() - 9) as u32;
        ch[3] = (rec_len >> 8) as u8;
        ch[4] = rec_len as u8;
        ch[6] = (hs_len >> 16) as u8;
        ch[7] = (hs_len >> 8) as u8;
        ch[8] = hs_len as u8;

        let hmac_key = ring_hmac::Key::new(ring_hmac::HMAC_SHA256, &secret_bytes);
        let tag = ring_hmac::sign(&hmac_key, &ch);
        let digest = tag.as_ref();
        ch[11..39].copy_from_slice(&digest[..28]);
        let ts_le = now_secs.to_le_bytes();
        for i in 0..4 {
            ch[39 + i] = digest[28 + i] ^ ts_le[i];
        }

        let mut mt_sock = TcpStream::connect(("127.0.0.1", mt_snap.port)).expect("connect MTProto");
        mt_sock.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        mt_sock.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
        mt_sock.write_all(&ch).unwrap();
        mt_sock.flush().unwrap();

        let mut srv_hello = [0u8; 191];
        mt_sock.read_exact(&mut srv_hello).expect("Fake-TLS ServerHello");
        assert_eq!(&srv_hello[0..3], &[0x16, 0x03, 0x03]);
        assert_eq!(&srv_hello[44..76], &session_id);
        assert_eq!(&srv_hello[133..136], &[0x17, 0x03, 0x03]);
        println!("MTProto Fake-TLS ServerHello + CCS + AppData verified!");

        // Build Obfuscated2 64-byte header targeting DC2 (dc=2) + intermediate protocol 0xeeeeeeee
        let mut init = [0u8; 64];
        loop {
            getrandom::getrandom(&mut init).unwrap();
            if init[0] != 0xEF && init[0] != 0x16 {
                break;
            }
        }
        init[56..60].copy_from_slice(&[0xee, 0xee, 0xee, 0xee]);
        init[60..62].copy_from_slice(&2_i16.to_le_bytes());

        let mut enc_key_hash = Sha256::new();
        enc_key_hash.update(&init[8..40]);
        enc_key_hash.update(&secret_bytes);
        let enc_key = enc_key_hash.finalize();
        let mut enc = Aes256Ctr::new_from_slices(enc_key.as_slice(), &init[40..56]).unwrap();

        let mut dec_pre = [0u8; 48];
        for i in 0..48 {
            dec_pre[i] = init[8 + 47 - i];
        }
        let mut dec_key_hash = Sha256::new();
        dec_key_hash.update(&dec_pre[..32]);
        dec_key_hash.update(&secret_bytes);
        let dec_key = dec_key_hash.finalize();
        let mut dec = Aes256Ctr::new_from_slices(dec_key.as_slice(), &dec_pre[32..48]).unwrap();

        let orig_tail: [u8; 8] = init[56..64].try_into().unwrap();
        let mut encrypted_init = init;
        enc.apply_keystream(&mut encrypted_init);
        encrypted_init[..56].copy_from_slice(&init[..56]);
        let _ = orig_tail;

        // req_pq_multi (constructor 0xbe7e8ef1) over unencrypted MTProto header
        let mut nonce = [0u8; 16];
        getrandom::getrandom(&mut nonce).unwrap();
        let mut body = Vec::new();
        body.extend_from_slice(&0_u64.to_le_bytes()); // auth_key_id = 0
        body.extend_from_slice(&((now_secs as u64) << 32).to_le_bytes()); // message_id
        body.extend_from_slice(&20_u32.to_le_bytes()); // msg len = 4 + 16
        body.extend_from_slice(&0xbe7e_8ef1_u32.to_le_bytes()); // req_pq_multi
        body.extend_from_slice(&nonce);

        let mut frame = Vec::new();
        frame.extend_from_slice(&(body.len() as u32).to_le_bytes());
        frame.extend_from_slice(&body);
        enc.apply_keystream(&mut frame);

        let mut app_payload = Vec::with_capacity(64 + frame.len());
        app_payload.extend_from_slice(&encrypted_init);
        app_payload.extend_from_slice(&frame);

        let mut tls_rec = Vec::with_capacity(5 + app_payload.len());
        tls_rec.extend_from_slice(&[0x17, 0x03, 0x03]);
        tls_rec.extend_from_slice(&(app_payload.len() as u16).to_be_bytes());
        tls_rec.extend_from_slice(&app_payload);
        mt_sock.write_all(&tls_rec).unwrap();
        mt_sock.flush().unwrap();

        // Read TLS ApplicationData back containing Telegram resPQ (0x05162463)
        let mut hdr = [0u8; 5];
        mt_sock.read_exact(&mut hdr).expect("MTProto response header");
        assert_eq!(&hdr[..3], &[0x17, 0x03, 0x03]);
        let plen = u16::from_be_bytes([hdr[3], hdr[4]]) as usize;
        let mut pbuf = vec![0u8; plen];
        mt_sock.read_exact(&mut pbuf).expect("MTProto resPQ body");
        dec.apply_keystream(&mut pbuf);
        // Intermediate 4-byte length + auth_key_id(8) + msg_id(8) + len(4) + constructor resPQ (0x05162463) + nonce(16)
        assert!(pbuf.len() >= 44, "resPQ too short: {}", pbuf.len());
        let ctor = u32::from_le_bytes(pbuf[24..28].try_into().unwrap());
        assert_eq!(ctor, 0x0516_2463, "Expected Telegram resPQ constructor 0x05162463");
        assert_eq!(&pbuf[28..44], &nonce, "resPQ echoed wrong nonce");
        println!("MTProto Flowseal Anycast CDN -> Telegram DC2 resPQ cryptographic roundtrip PASSED!");

        drop(mt_sock);
        ctrl.stop();

        // Now verify SOCKS5 Flowseal Anycast CDN end-to-end
        cfg.proxy_mode = "SOCKS5".to_owned();
        cfg.active_mode = "SOCKS5".to_owned();
        cfg.socks5_uplink_mode = 1; // Flowseal Anycast CDN
        let s5_snap = ctrl.start(&cfg).expect("start SOCKS5 Flowseal");
        assert!(s5_snap.running && s5_snap.port > 0, "SOCKS5 failed to bind");
        println!("SOCKS5 listening on 127.0.0.1:{} ({})", s5_snap.port, s5_snap.uplink_label);

        let mut s5 = TcpStream::connect(("127.0.0.1", s5_snap.port)).expect("connect SOCKS5");
        s5.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
        s5.set_write_timeout(Some(Duration::from_secs(10))).unwrap();
        s5.write_all(&[0x05, 0x01, 0x00]).unwrap();
        let mut greet = [0u8; 2];
        s5.read_exact(&mut greet).unwrap();
        assert_eq!(greet, [0x05, 0x00]);

        // CONNECT 149.154.167.50:443 (Telegram DC2)
        s5.write_all(&[0x05, 0x01, 0x00, 0x01, 149, 154, 167, 50, 0x01, 0xBB]).unwrap();
        let mut rep = [0u8; 10];
        s5.read_exact(&mut rep).unwrap();
        assert_eq!(&rep[..2], &[0x05, 0x00], "SOCKS5 CONNECT failed: {:?}", rep);

        // Send direct Obfuscated2 req_pq_multi (no proxy secret) through SOCKS5 -> Flowseal -> DC2
        let mut init5 = [0u8; 64];
        loop {
            getrandom::getrandom(&mut init5).unwrap();
            if init5[0] != 0xEF && init5[0] != 0x16 {
                break;
            }
        }
        init5[56..60].copy_from_slice(&[0xee, 0xee, 0xee, 0xee]);
        init5[60..62].copy_from_slice(&2_i16.to_le_bytes());
        let mut enc5 = Aes256Ctr::new_from_slices(&init5[8..40], &init5[40..56]).unwrap();
        let mut dec5_pre = [0u8; 48];
        for i in 0..48 {
            dec5_pre[i] = init5[8 + 47 - i];
        }
        let mut dec5 = Aes256Ctr::new_from_slices(&dec5_pre[..32], &dec5_pre[32..48]).unwrap();
        let mut enc_init5 = init5;
        enc5.apply_keystream(&mut enc_init5);
        enc_init5[..56].copy_from_slice(&init5[..56]);

        let mut nonce5 = [0u8; 16];
        getrandom::getrandom(&mut nonce5).unwrap();
        let mut body5 = Vec::new();
        body5.extend_from_slice(&0_u64.to_le_bytes());
        body5.extend_from_slice(&((now_secs as u64) << 32).to_le_bytes());
        body5.extend_from_slice(&20_u32.to_le_bytes());
        body5.extend_from_slice(&0xbe7e_8ef1_u32.to_le_bytes());
        body5.extend_from_slice(&nonce5);
        let mut frame5 = Vec::new();
        frame5.extend_from_slice(&(body5.len() as u32).to_le_bytes());
        frame5.extend_from_slice(&body5);
        enc5.apply_keystream(&mut frame5);

        s5.write_all(&enc_init5).unwrap();
        s5.write_all(&frame5).unwrap();
        s5.flush().unwrap();

        let mut len_buf = [0u8; 4];
        s5.read_exact(&mut len_buf).expect("SOCKS5 resPQ length");
        dec5.apply_keystream(&mut len_buf);
        let rlen = u32::from_le_bytes(len_buf) as usize;
        assert!(rlen >= 40 && rlen < 4096, "unexpected SOCKS5 resPQ frame len {rlen}");
        let mut rbuf = vec![0u8; rlen];
        s5.read_exact(&mut rbuf).expect("SOCKS5 resPQ body");
        dec5.apply_keystream(&mut rbuf);
        let ctor5 = u32::from_le_bytes(rbuf[20..24].try_into().unwrap());
        assert_eq!(ctor5, 0x0516_2463, "Expected Telegram resPQ via SOCKS5");
        assert_eq!(&rbuf[24..40], &nonce5, "SOCKS5 resPQ echoed wrong nonce");
        println!("SOCKS5 Flowseal Anycast CDN -> Telegram DC2 resPQ cryptographic roundtrip PASSED!");

        drop(s5);
        ctrl.stop();
        let _ = std::fs::remove_dir_all(cache);
    }
}

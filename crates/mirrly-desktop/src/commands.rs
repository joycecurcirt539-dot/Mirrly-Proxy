//! Tauri v2 IPC command surface for Mirrly TG Proxy UI.

use std::{fs, path::PathBuf, sync::Arc};

use mirrly_masque::{
    controller::MasqueStatusSnapshot,
    identity::{self, MasqueAccountSummary},
};
use mirrly_snake::SnakeGameState;
use serde_json::Value;
use tauri::{AppHandle, Manager, State};

use crate::{
    cloudflare::{CloudflareAccount, CloudflareStatusDto, CloudflareWorkerSummary},
    config::{self, DesktopConfig, WorkerProfile},
    engine::{DiagnosticStepResult, ProxyStatsSnapshot},
    history::SessionRecord,
    logs::{self, LogEntry},
    state::{AppState, DashboardSnapshot},
    timer_schedule::SleepTimerState,
    tray,
    updater::{self, UpdateCheckResult},
    windows_os,
};

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UwpAppLoopbackDto {
    pub package_family: String,
    pub display_name: String,
    pub sid_string: String,
    pub exempt: bool,
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UwpLoopbackStatusDto {
    pub apps: Vec<UwpAppLoopbackDto>,
    pub all_exempt: bool,
    pub needs_fix: bool,
    pub error: Option<String>,
}

fn map_uwp_status(st: mirrly_uwp::UwpLoopbackStatus) -> UwpLoopbackStatusDto {
    UwpLoopbackStatusDto {
        apps: st
            .apps
            .into_iter()
            .map(|a| UwpAppLoopbackDto {
                package_family: a.package_family,
                display_name: a.display_name,
                sid_string: a.sid_string,
                exempt: a.exempt,
            })
            .collect(),
        all_exempt: st.all_exempt,
        needs_fix: st.needs_fix,
        error: st.error,
    }
}

#[tauri::command]
pub fn get_dashboard_state(state: State<'_, Arc<AppState>>) -> DashboardSnapshot {
    state.snapshot()
}

fn merge_json(dst: &mut Value, src: Value) {
    match (dst, src) {
        (Value::Object(dst_map), Value::Object(src_map)) => {
            for (k, v) in src_map {
                match dst_map.get_mut(&k) {
                    Some(existing) if existing.is_object() && v.is_object() => {
                        merge_json(existing, v);
                    }
                    _ => {
                        dst_map.insert(k, v);
                    }
                }
            }
        }
        (dst_slot, src_val) => *dst_slot = src_val,
    }
}

fn proxy_engine_knobs_changed(prev: &DesktopConfig, next: &DesktopConfig) -> bool {
    prev.socks5_uplink_mode != next.socks5_uplink_mode
        || prev.socks5_optimistic != next.socks5_optimistic
        || prev.use_worker_mtproto != next.use_worker_mtproto
        || prev.cf_proxy_enabled != next.cf_proxy_enabled
        || prev.cf_worker_domain != next.cf_worker_domain
        || prev.active_worker_id_mtproto != next.active_worker_id_mtproto
        || prev.active_worker_id_socks5 != next.active_worker_id_socks5
        || prev.custom_workers.len() != next.custom_workers.len()
        || prev.custom_workers.iter().zip(next.custom_workers.iter()).any(|(a, b)| {
            a.id != b.id || a.domain != b.domain || a.name != b.name
        })
        || prev.secret_hex != next.secret_hex
        || prev.tls_enabled != next.tls_enabled
        || prev.upstream_tls_enabled != next.upstream_tls_enabled
        || prev.fake_tls_domain != next.fake_tls_domain
        || prev.socks5_username != next.socks5_username
        || prev.socks5_password != next.socks5_password
        || prev.speed_preset != next.speed_preset
        || prev.mtproto_standby_per_slot != next.mtproto_standby_per_slot
        || prev.buffer_size_bytes != next.buffer_size_bytes
        || prev.tcp_no_delay != next.tcp_no_delay
        || prev.dial_throttling != next.dial_throttling
        || prev.tls_fingerprint_profile != next.tls_fingerprint_profile
        || prev.tls_record_padding != next.tls_record_padding
        || prev.tls_client_hello_split != next.tls_client_hello_split
        || prev.tls_split_all_domains != next.tls_split_all_domains
        || prev.ws_http_fallback != next.ws_http_fallback
        || prev.media_gateway_mode != next.media_gateway_mode
        || prev.socks5_safe_media_handshake != next.socks5_safe_media_handshake
        || prev.media_cdn_stripe != next.media_cdn_stripe
        || prev.flowseal_per_dc_enabled != next.flowseal_per_dc_enabled
        || prev.flowseal_dc_domains != next.flowseal_dc_domains
        || prev.ipv6_only_network != next.ipv6_only_network
        || prev.auto_pilot_mode != next.auto_pilot_mode
        || prev.doh_mode != next.doh_mode
        || prev.tls_split_mode != next.tls_split_mode
        || prev.tls_split_delay_ms != next.tls_split_delay_ms
        || prev.tls_record_fragment != next.tls_record_fragment
        || prev.tcp_mss_bytes != next.tcp_mss_bytes
        || prev.zombie_pool_max_age_secs != next.zombie_pool_max_age_secs
}

#[tauri::command]
pub async fn update_config(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    patch: Value,
) -> Result<DashboardSnapshot, String> {
    let autostart_changed;
    let language_changed;
    let active_language;
    let should_restart_proxy;
    let masque_changed;
    let new_masque_cfg;
    {
        let mut guard = state.config.lock().expect("cfg lock");
        let mut merged_val = serde_json::to_value(&*guard).map_err(|e| e.to_string())?;
        merge_json(&mut merged_val, patch);
        let mut merged_cfg: DesktopConfig =
            serde_json::from_value(merged_val).map_err(|e| e.to_string())?;
        config::normalize_loaded_config(&mut merged_cfg);

        autostart_changed = guard.system.autostart != merged_cfg.system.autostart;
        language_changed = guard.appearance.language != merged_cfg.appearance.language;
        active_language = merged_cfg.appearance.language.clone();

        let port_or_host_changed = guard.proxy_mode != merged_cfg.proxy_mode
            || guard.mtproto_port != merged_cfg.mtproto_port
            || guard.socks5_port != merged_cfg.socks5_port
            || guard.allow_lan_proxy != merged_cfg.allow_lan_proxy;
        let engine_changed = proxy_engine_knobs_changed(&guard, &merged_cfg);
        masque_changed = serde_json::to_value(&guard.masque).ok()
            != serde_json::to_value(&merged_cfg.masque).ok();
        new_masque_cfg = merged_cfg.masque.clone();

        should_restart_proxy = state.proxy.is_running() && port_or_host_changed;
        let should_reapply = state.proxy.is_running() && !port_or_host_changed && engine_changed;

        *guard = merged_cfg;
        config::save_config(&state.data_dir, &guard)?;
        if autostart_changed {
            windows_os::set_autostart(guard.system.autostart)?;
        }
        if should_reapply {
            state.proxy.apply_config(&guard, false);
        }
    }
    if language_changed {
        tray::refresh_tray_menu(&app, &active_language);
    }
    if should_restart_proxy {
        let _ = state.start_proxy_sync()?;
    }
    if masque_changed {
        let phase = state.masque.snapshot().phase;
        if matches!(phase.as_str(), "connected" | "connecting" | "reconnecting") {
            let _ = state.masque.stop().await;
            let _ = state.masque.start(new_masque_cfg).await?;
        }
    }
    Ok(state.snapshot())
}

#[tauri::command]
pub fn regenerate_secret(state: State<'_, Arc<AppState>>) -> Result<DashboardSnapshot, String> {
    {
        let mut guard = state.config.lock().expect("cfg");
        guard.secret_hex = config::generate_random_secret_hex();
        config::save_config(&state.data_dir, &guard)?;
        if state.proxy.is_running() {
            state.proxy.apply_config(&guard, false);
        }
    }
    Ok(state.snapshot())
}

#[tauri::command]
pub fn set_active_mode(
    state: State<'_, Arc<AppState>>,
    mode: String,
) -> Result<DashboardSnapshot, String> {
    let norm = match mode.to_ascii_uppercase().as_str() {
        "SOCKS5" => "SOCKS5",
        "VPN" | "MASQUE" => "VPN",
        _ => "MTPROTO",
    }
    .to_owned();

    let was_running_proxy = state.proxy.is_running();
    let switched_proxy_proto;
    {
        let mut guard = state.config.lock().expect("cfg");
        guard.active_mode = norm.clone();
        switched_proxy_proto = (norm == "MTPROTO" || norm == "SOCKS5") && guard.proxy_mode != norm;
        if norm == "MTPROTO" || norm == "SOCKS5" {
            guard.proxy_mode = norm.clone();
        }
        config::save_config(&state.data_dir, &guard)?;
    }

    if was_running_proxy && switched_proxy_proto {
        state.stop_proxy_sync();
        let _ = state.start_proxy_sync()?;
    }
    Ok(state.snapshot())
}

#[tauri::command]
pub fn start_proxy(state: State<'_, Arc<AppState>>) -> Result<ProxyStatsSnapshot, String> {
    state.start_proxy_sync()
}

#[tauri::command]
pub fn stop_proxy(state: State<'_, Arc<AppState>>) -> ProxyStatsSnapshot {
    state.stop_proxy_sync();
    let cfg = state.config.lock().expect("cfg").clone();
    state.proxy.snapshot(&cfg)
}

#[tauri::command]
pub fn warm_proxy_pool(state: State<'_, Arc<AppState>>) {
    state.proxy.warm_pool();
}

#[tauri::command]
pub fn reset_proxy_sockets(state: State<'_, Arc<AppState>>) {
    state.proxy.reset_sockets();
}

#[tauri::command]
pub fn start_auto_calibration(
    state: State<'_, Arc<AppState>>,
    force_recalibrate: Option<bool>,
) -> Result<DashboardSnapshot, String> {
    let cfg = {
        let mut guard = state.config.lock().expect("cfg");
        guard.auto_pilot_mode = 1;
        config::save_config(&state.data_dir, &guard)?;
        guard.clone()
    };
    state.proxy.apply_config(&cfg, false);
    let _ = state
        .proxy
        .start_auto_calibration(&cfg, force_recalibrate.unwrap_or(true), 45_000);
    Ok(state.snapshot())
}

#[tauri::command]
pub fn cancel_auto_calibration(state: State<'_, Arc<AppState>>) -> Value {
    state.proxy.cancel_auto_calibration();
    state.proxy.get_auto_calibration_status()
}

#[tauri::command]
pub fn reset_auto_calibration_cache(state: State<'_, Arc<AppState>>) -> Value {
    state.proxy.reset_auto_calibration_cache();
    state.proxy.get_auto_calibration_status()
}

#[tauri::command]
pub fn get_auto_calibration_status(state: State<'_, Arc<AppState>>) -> Value {
    state.proxy.get_auto_calibration_status()
}

#[tauri::command]
pub fn get_engine_settings_json(state: State<'_, Arc<AppState>>) -> Value {
    state.proxy.get_engine_settings_json()
}

#[tauri::command]
pub async fn start_masque(state: State<'_, Arc<AppState>>) -> Result<MasqueStatusSnapshot, String> {
    let was_connected = state.masque.snapshot().phase == "connected";
    let cfg = state.config.lock().expect("cfg").masque.clone();
    let snap = state.masque.start(cfg).await?;
    if snap.phase == "connected" && !was_connected {
        state.history.lock().expect("hist").begin_session("VPN", "MASQUE");
    }
    Ok(snap)
}

#[tauri::command]
pub async fn stop_masque(state: State<'_, Arc<AppState>>) -> Result<MasqueStatusSnapshot, String> {
    let snap = state.masque.stop().await?;
    state.history.lock().expect("hist").finish_active("COMPLETED");
    Ok(snap)
}

#[tauri::command]
pub async fn recover_masque(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    state.masque.recover_stale().await
}

#[tauri::command]
pub async fn get_masque_account(state: State<'_, Arc<AppState>>) -> Result<MasqueAccountSummary, String> {
    Ok(state.masque.account_summary().await)
}

#[tauri::command]
pub async fn masque_register_free(state: State<'_, Arc<AppState>>) -> Result<MasqueAccountSummary, String> {
    let name = identity::default_device_name();
    let id = identity::register_free(&state.data_dir, &name).await?;
    Ok(MasqueAccountSummary::from_identity(&id, Some("free")))
}

#[tauri::command]
pub async fn masque_bind_license(
    state: State<'_, Arc<AppState>>,
    license_key: String,
) -> Result<MasqueAccountSummary, String> {
    let name = identity::default_device_name();
    let (_, summary) = identity::bind_license(&state.data_dir, &license_key, &name).await?;
    Ok(summary)
}

#[tauri::command]
pub async fn masque_unbind_license(state: State<'_, Arc<AppState>>) -> Result<MasqueAccountSummary, String> {
    let name = identity::default_device_name();
    let (_, summary) = identity::unbind_license(&state.data_dir, &name).await?;
    Ok(summary)
}

#[tauri::command]
pub async fn masque_refresh_account(state: State<'_, Arc<AppState>>) -> Result<MasqueAccountSummary, String> {
    let name = identity::default_device_name();
    identity::refresh_account_status(&state.data_dir, &name).await
}

#[tauri::command]
pub fn masque_import_secret(
    state: State<'_, Arc<AppState>>,
    secret: String,
) -> Result<MasqueAccountSummary, String> {
    identity::import_secret(&state.data_dir, &secret)
}

#[tauri::command]
pub fn masque_export_secret(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    identity::export_secret(&state.data_dir).map(|z| (*z).clone())
}

#[tauri::command]
pub fn masque_clear_account(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    identity::delete_identity(&state.data_dir)
}

#[tauri::command]
pub async fn connect_telegram_deep_link(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    let s = state.inner().clone();
    let route = run_off_tokio(move || -> Result<String, String> {
        let (active_mode, proxy_mode) = {
            let cfg = s.config.lock().expect("cfg");
            (cfg.active_mode.clone(), cfg.proxy_mode.clone())
        };
        if active_mode.eq_ignore_ascii_case("VPN") && !s.proxy.is_running() {
            return Err("Telegram proxy deep-link requires MTProto or SOCKS5 mode".to_owned());
        }
        let started_snap = if !s.proxy.is_running() {
            if proxy_mode.eq_ignore_ascii_case("MTPROTO")
                || proxy_mode.eq_ignore_ascii_case("SOCKS5")
            {
                Some(s.start_proxy_sync()?)
            } else {
                None
            }
        } else {
            None
        };
        let url = {
            let cfg = s.config.lock().expect("cfg");
            let snap = started_snap.unwrap_or_else(|| s.proxy.snapshot(&cfg));
            snap.link
        };
        windows_os::open_telegram_deep_link(&url)
    })
    .await?;

    match route {
        Ok(via) => {
            logs::log_info("Telegram", &format!("Deep-link opened via {via}"));
            Ok(())
        }
        Err(err) => {
            logs::log_error("Telegram", &format!("Deep-link failed: {err}"));
            Err(err)
        }
    }
}

#[tauri::command]
pub fn copy_text_to_clipboard(text: String) -> Result<(), String> {
    windows_os::copy_to_clipboard(&text)
}

#[tauri::command]
pub fn open_external_url(url: String) -> Result<(), String> {
    windows_os::open_validated_uri(&url)
}

#[tauri::command]
pub fn open_app_data_folder(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    windows_os::open_folder(&state.data_dir)
}

#[tauri::command]
pub fn set_sleep_timer(state: State<'_, Arc<AppState>>, minutes: u64) -> SleepTimerState {
    if minutes == 0 {
        state.timer.cancel()
    } else {
        state.timer.set_minutes(minutes)
    }
}

#[tauri::command]
pub fn get_session_history(state: State<'_, Arc<AppState>>) -> Vec<SessionRecord> {
    state.history.lock().expect("hist").list().to_vec()
}

#[tauri::command]
pub fn clear_session_history(state: State<'_, Arc<AppState>>) {
    state.history.lock().expect("hist").clear();
}

#[tauri::command]
pub fn get_logs(
    level: Option<String>,
    query: Option<String>,
    limit: Option<usize>,
) -> Vec<LogEntry> {
    logs::get_logs(level.as_deref(), query.as_deref(), limit.unwrap_or(500))
}

#[tauri::command]
pub fn clear_logs() {
    logs::clear_logs();
}

#[tauri::command]
pub fn export_logs(state: State<'_, Arc<AppState>>) -> Result<String, String> {
    let out = state.data_dir.join(format!(
        "mirrly-logs-{}.txt",
        chrono::Local::now().format("%Y%m%d-%H%M%S")
    ));
    let _count = logs::export_logs_text(&out)?;
    Ok(out.to_string_lossy().into_owned())
}

async fn run_off_tokio<F, R>(f: F) -> Result<R, String>
where
    F: FnOnce() -> R + Send + 'static,
    R: Send + 'static,
{
    let (tx, rx) = tokio::sync::oneshot::channel();
    std::thread::Builder::new()
        .name("mirrly-engine-probe".to_owned())
        .spawn(move || {
            let res = f();
            let _ = tx.send(res);
        })
        .map_err(|e| format!("Failed to spawn probe thread: {e}"))?;
    rx.await
        .map_err(|_| "Probe thread terminated unexpectedly".to_owned())
}

#[tauri::command]
pub async fn ping_worker_domain(
    state: State<'_, Arc<AppState>>,
    domain: String,
) -> Result<i32, String> {
    let s = state.inner().clone();
    run_off_tokio(move || s.proxy.ping_worker(&domain, 4500)).await
}

#[tauri::command]
pub async fn probe_transport_health(
    state: State<'_, Arc<AppState>>,
    mode: String,
    domain: String,
) -> Result<Value, String> {
    let s = state.inner().clone();
    run_off_tokio(move || s.proxy.probe_transport(&mode, &domain, 5000)).await
}

#[tauri::command]
pub async fn run_network_diagnostics(
    state: State<'_, Arc<AppState>>,
) -> Result<Vec<DiagnosticStepResult>, String> {
    let s = state.inner().clone();
    let cfg = s.config.lock().expect("cfg").clone();
    run_off_tokio(move || s.proxy.run_full_diagnostics(&cfg)).await
}

#[tauri::command]
pub async fn get_uwp_loopback_status() -> Result<UwpLoopbackStatusDto, String> {
    tokio::task::spawn_blocking(|| map_uwp_status(mirrly_uwp::inspect_unigram_loopback()))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
pub async fn grant_uwp_loopback_exemption() -> Result<UwpLoopbackStatusDto, String> {
    tokio::task::spawn_blocking(|| {
        windows_os::run_self_elevated_and_wait("--grant-uwp-loopback")?;
        Ok(map_uwp_status(mirrly_uwp::inspect_unigram_loopback()))
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn add_or_update_worker(
    state: State<'_, Arc<AppState>>,
    worker: WorkerProfile,
    set_active_for_mode: Option<String>,
) -> Result<DashboardSnapshot, String> {
    let mut w = worker;
    w.domain = config::sanitize_domain(&w.domain);
    if w.domain.is_empty() {
        return Err("Worker domain cannot be empty".to_owned());
    }
    if w.id.trim().is_empty() {
        w.id = uuid::Uuid::new_v4().to_string();
    }
    {
        let mut guard = state.config.lock().expect("cfg");
        if let Some(existing) = guard.custom_workers.iter_mut().find(|x| x.id == w.id) {
            *existing = w.clone();
        } else {
            guard.custom_workers.push(w.clone());
        }
        if let Some(mode) = set_active_for_mode {
            if mode.eq_ignore_ascii_case("SOCKS5") {
                guard.active_worker_id_socks5 = Some(w.id);
                guard.socks5_uplink_mode = 0;
            } else if mode.eq_ignore_ascii_case("MTPROTO") {
                guard.active_worker_id_mtproto = Some(w.id);
                guard.use_worker_mtproto = true;
            }
        }
        config::save_config(&state.data_dir, &guard)?;
        if state.proxy.is_running() {
            state.proxy.apply_config(&guard, false);
        }
    }
    Ok(state.snapshot())
}

#[tauri::command]
pub fn remove_worker(
    state: State<'_, Arc<AppState>>,
    worker_id: String,
) -> Result<DashboardSnapshot, String> {
    {
        let mut guard = state.config.lock().expect("cfg");
        guard.custom_workers.retain(|w| w.id != worker_id);
        if guard.active_worker_id_mtproto.as_deref() == Some(&worker_id) {
            guard.active_worker_id_mtproto = None;
        }
        if guard.active_worker_id_socks5.as_deref() == Some(&worker_id) {
            guard.active_worker_id_socks5 = None;
        }
        config::save_config(&state.data_dir, &guard)?;
        if state.proxy.is_running() {
            state.proxy.apply_config(&guard, false);
        }
    }
    Ok(state.snapshot())
}

#[tauri::command]
pub fn get_cloudflare_status(state: State<'_, Arc<AppState>>) -> CloudflareStatusDto {
    state.cloudflare.status()
}

#[tauri::command]
pub async fn start_cloudflare_oauth(state: State<'_, Arc<AppState>>) -> Result<CloudflareStatusDto, String> {
    state.cloudflare.start_oauth_pkce().await?;
    Ok(state.cloudflare.status())
}

#[tauri::command]
pub fn set_cloudflare_api_token(
    state: State<'_, Arc<AppState>>,
    token: String,
) -> Result<CloudflareStatusDto, String> {
    state.cloudflare.set_api_token(&token)?;
    Ok(state.cloudflare.status())
}

#[tauri::command]
pub fn logout_cloudflare(state: State<'_, Arc<AppState>>) -> CloudflareStatusDto {
    state.cloudflare.logout();
    state.cloudflare.status()
}

#[tauri::command]
pub async fn cloudflare_list_accounts(state: State<'_, Arc<AppState>>) -> Result<Vec<CloudflareAccount>, String> {
    state.cloudflare.list_accounts().await
}

#[tauri::command]
pub async fn cloudflare_list_workers(
    state: State<'_, Arc<AppState>>,
    account_id: String,
) -> Result<Vec<CloudflareWorkerSummary>, String> {
    let sub = state
        .cloudflare
        .get_or_ensure_subdomain(&account_id, None)
        .await?;
    state
        .cloudflare
        .list_workers(&account_id, sub.as_deref())
        .await
}

#[tauri::command]
pub async fn cloudflare_deploy_worker(
    state: State<'_, Arc<AppState>>,
    account_id: String,
    script_name: String,
    worker_label: Option<String>,
) -> Result<WorkerProfile, String> {
    let domain = state
        .cloudflare
        .deploy_mirrly_worker(&account_id, &script_name)
        .await?;
    let profile = WorkerProfile {
        id: uuid::Uuid::new_v4().to_string(),
        name: worker_label
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| script_name.clone()),
        domain: domain.clone(),
        is_developer: false,
        note: "Cloudflare Auto-Deploy".to_owned(),
    };
    {
        let mut g = state.config.lock().expect("cfg");
        g.custom_workers.push(profile.clone());
        if g.cf_worker_domain.is_empty() {
            g.cf_worker_domain = domain;
        }
        config::save_config(&state.data_dir, &g)?;
    }
    Ok(profile)
}

#[tauri::command]
pub async fn cloudflare_delete_worker(
    state: State<'_, Arc<AppState>>,
    account_id: String,
    script_name: String,
) -> Result<(), String> {
    state.cloudflare.delete_worker(&account_id, &script_name).await
}

#[tauri::command]
pub async fn pick_and_install_custom_wallpaper(
    state: State<'_, Arc<AppState>>,
) -> Result<Option<String>, String> {
    let picked = tokio::task::spawn_blocking(|| {
        windows_os::pick_file_dialog(
            "Select Wallpaper Image or Video",
            "Media Files (*.png;*.jpg;*.jpeg;*.webp;*.mp4;*.webm)\0*.png;*.jpg;*.jpeg;*.webp;*.mp4;*.webm\0\0",
        )
    })
    .await
    .map_err(|e| e.to_string())?;

    let Some(src) = picked else {
        return Ok(None);
    };
    let ext = src
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("png")
        .to_ascii_lowercase();
    let filename = format!("custom_{}.{}", uuid::Uuid::new_v4().simple(), ext);
    let dest_dir = state.data_dir.join("wallpapers");
    fs::create_dir_all(&dest_dir).map_err(|e| e.to_string())?;
    let dest = dest_dir.join(&filename);
    fs::copy(&src, &dest).map_err(|e| e.to_string())?;

    let custom_url = format!("mirrlylocal://localhost/{filename}");
    {
        let mut g = state.config.lock().expect("cfg");
        g.appearance.custom_wallpaper_path = Some(custom_url.clone());
        g.appearance.wallpaper_preset = "CUSTOM".to_owned();
        config::save_config(&state.data_dir, &g)?;
    }
    Ok(Some(custom_url))
}

#[tauri::command]
pub fn pick_custom_svg_file() -> Result<Option<String>, String> {
    let Some(path) = windows_os::pick_file_dialog("Select Custom SVG Icon", "SVG (*.svg)\0*.svg\0\0") else {
        return Ok(None);
    };
    let text = fs::read_to_string(path).map_err(|e| e.to_string())?;
    if text.len() > 256 * 1024 {
        return Err("SVG file too large (max 256 KB)".to_owned());
    }
    Ok(Some(text))
}

#[tauri::command]
pub async fn check_for_updates(state: State<'_, Arc<AppState>>) -> Result<UpdateCheckResult, String> {
    let res = updater::check_for_updates(env!("CARGO_PKG_VERSION")).await?;
    *state.last_update.lock().expect("upd") = Some(res.clone());
    Ok(res)
}

#[tauri::command]
pub fn snake_init(state: State<'_, Arc<AppState>>, width: i32, height: i32) -> SnakeGameState {
    let mut s = state.snake.lock().expect("snake");
    s.reconfigure(width, height);
    s.state()
}

#[tauri::command]
pub fn snake_set_walls_kill(state: State<'_, Arc<AppState>>, walls_kill: bool) -> SnakeGameState {
    let mut s = state.snake.lock().expect("snake");
    s.set_walls_kill(walls_kill);
    s.state()
}

#[tauri::command]
pub fn snake_step(
    state: State<'_, Arc<AppState>>,
    manual_dir: u8,
    is_ai: bool,
) -> (i32, SnakeGameState) {
    let mut s = state.snake.lock().expect("snake");
    let code = s.step(manual_dir, is_ai);
    (code, s.state())
}

#[tauri::command]
pub fn snake_reset(state: State<'_, Arc<AppState>>, evolve: bool) -> SnakeGameState {
    let mut s = state.snake.lock().expect("snake");
    if evolve {
        s.train_generation();
    }
    s.reset();
    s.state()
}

#[tauri::command]
pub fn window_minimize(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let state = app.state::<Arc<AppState>>();
        let hide_on_min = state.config.lock().expect("cfg").system.minimize_to_tray;
        if hide_on_min {
            // Destroy WebView2 completely on tray minimize so idle RAM stays near zero.
            let _ = win.destroy();
        } else {
            let _ = win.minimize();
        }
    }
}

#[tauri::command]
pub fn window_close_to_tray(app: AppHandle) {
    if let Some(win) = app.get_webview_window("main") {
        let state = app.state::<Arc<AppState>>();
        let min_to_tray = state.config.lock().expect("cfg").system.minimize_to_tray;
        if min_to_tray {
            let _ = win.destroy();
        } else {
            let _ = PathBuf::new();
            state.stop_proxy_sync();
            let masque = state.inner().clone();
            tauri::async_runtime::block_on(async move {
                let _ = masque.masque.stop().await;
            });
            app.exit(0);
        }
    }
}

#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrayWindowState {
    pub main_visible: bool,
    pub update_available_version: Option<String>,
}

#[tauri::command]
pub fn tray_get_window_state(app: AppHandle, state: State<'_, Arc<AppState>>) -> TrayWindowState {
    let main_visible = app
        .get_webview_window("main")
        .map(|w| w.is_visible().unwrap_or(false) && !w.is_minimized().unwrap_or(false))
        .unwrap_or(false);
    let update_available_version = state
        .last_update
        .lock()
        .expect("upd")
        .as_ref()
        .filter(|u| u.is_update_available && !u.version_name.is_empty())
        .map(|u| u.version_name.clone());
    TrayWindowState {
        main_visible,
        update_available_version,
    }
}

#[tauri::command]
pub fn tray_open_main(app: AppHandle, section: Option<String>) {
    tray::open_main_and_navigate(&app, section);
}

#[tauri::command]
pub fn tray_toggle_main_window(app: AppHandle) {
    tray::toggle_main_window(&app);
}

#[tauri::command]
pub fn tray_hide_popup(app: AppHandle) {
    tray::hide_tray_popup(&app);
}

#[tauri::command]
pub fn tray_resize_popup(app: AppHandle, width: f64, height: f64) {
    tray::resize_and_reposition_tray_popup(&app, width, height);
}

#[tauri::command]
pub fn tray_exit_app(app: AppHandle, state: State<'_, Arc<AppState>>) {
    tray::hide_tray_popup(&app);
    state.stop_proxy_sync();
    let masque = state.inner().clone();
    tauri::async_runtime::block_on(async move {
        let _ = masque.masque.stop().await;
    });
    app.exit(0);
}

#[cfg(test)]
mod tests {
    use super::run_off_tokio;

    #[tokio::test]
    async fn run_off_tokio_executes_engine_ffi_without_panic() {
        let dir = std::env::temp_dir().join(format!("mirrly-diag-test-{}", std::process::id()));
        let proxy = crate::engine::ProxyEngineController::new(&dir);
        let rtt = run_off_tokio(move || proxy.ping_host("127.0.0.1", 1, 150))
            .await
            .expect("off-tokio thread should finish without panicking");
        assert!(rtt >= -1);
    }
}

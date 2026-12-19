//! Desktop persistent configuration, DPAPI-encrypted secret fields, and Telegram deep links.

use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
};

use mirrly_masque::{controller::MasqueStartConfig, dpapi};
use serde::{Deserialize, Serialize};
use zeroize::Zeroize;

const SECRET_ENTROPY: &[u8] = b"MirrlyTgProxy.ConfigSecrets.v1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkerProfile {
    pub id: String,
    pub name: String,
    pub domain: String,
    #[serde(default)]
    pub is_developer: bool,
    #[serde(default)]
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ScheduleRuleConfig {
    pub enabled: bool,
    pub auto_start_enabled: bool,
    pub auto_stop_enabled: bool,
    pub start_hour: u8,
    pub start_minute: u8,
    pub stop_hour: u8,
    pub stop_minute: u8,
    /// Bitmask Mon=1..Sun=64 (127 = every day)
    pub days_mask: u8,
}

impl Default for ScheduleRuleConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            auto_start_enabled: true,
            auto_stop_enabled: false,
            start_hour: 9,
            start_minute: 0,
            stop_hour: 23,
            stop_minute: 0,
            days_mask: 127,
        }
    }
}

fn default_auto_pilot_mode() -> i32 {
    2
}

fn default_doh_mode() -> String {
    "auto".to_owned()
}

fn default_tls_split_mode() -> String {
    "sni_mid".to_owned()
}

fn default_tls_split_delay_ms() -> i32 {
    5
}

fn default_zombie_pool_max_age_secs() -> i32 {
    180
}

fn default_custom_accent_hex() -> String {
    "#00F5D4".to_owned()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppearanceConfig {
    pub accent_mode: String, // "PROTOCOL_DEFAULT" | "STEALTH" | "CYBER_RUBY" | "ACID_LIME" | "ELECTRIC_AMBER" | "COBALT_BLUE" | "MATRIX_GREEN" | "WINDOWS_DWM" | "CUSTOM"
    #[serde(default = "default_custom_accent_hex")]
    pub custom_accent_hex: String,
    pub wallpaper_preset: String, // "SPACE_TOILET_VIDEO" | "SHADER_GRID" | "SHADER_STREAM" | "SHADER_SCANLINES" | "GRASS" | "BREEZE" | "RANALDU" | "CUSTOM" | "NONE"
    pub custom_wallpaper_path: Option<String>,
    pub wallpaper_dim: f32,
    pub wallpaper_blur: f32,
    pub central_button_preset: String, // "MIRRLY_MASCOT" | "WARP_GLIDER" | "WARP_CLOUD" | "CYBER_AEGIS" | "CUSTOM_SVG"
    pub custom_button_svg: String,
    pub mascot_scale: f32,
    pub icon_scale: f32,
    pub button_size: f32,
    pub particle_style: String, // "CONSTELLATION" | "MATRIX_RAIN" | "AURORA_ORBIT"
    pub particles_enabled: bool,
    pub particle_count: u32,
    pub particle_speed: f32,
    pub mouse_parallax: bool,
    pub ui_scale: f32,
    pub orbital_scale: f32,
    pub corner_style: String, // "ROUNDED" | "SHARP" | "PILL"
    pub animations_disabled: bool,
    pub language: String, // "ru" | "en" | "fa"
}

impl Default for AppearanceConfig {
    fn default() -> Self {
        Self {
            accent_mode: "PROTOCOL_DEFAULT".to_owned(),
            custom_accent_hex: default_custom_accent_hex(),
            wallpaper_preset: "SPACE_TOILET_VIDEO".to_owned(),
            custom_wallpaper_path: None,
            wallpaper_dim: 0.55,
            wallpaper_blur: 0.0,
            central_button_preset: "MIRRLY_MASCOT".to_owned(),
            custom_button_svg: String::new(),
            mascot_scale: 1.0,
            icon_scale: 1.0,
            button_size: 1.0,
            particle_style: "CONSTELLATION".to_owned(),
            particles_enabled: true,
            particle_count: 42,
            particle_speed: 1.0,
            mouse_parallax: true,
            ui_scale: 1.0,
            orbital_scale: 1.0,
            corner_style: "ROUNDED".to_owned(),
            animations_disabled: false,
            language: "ru".to_owned(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SystemConfig {
    pub autostart: bool,
    pub start_minimized: bool,
    pub minimize_to_tray: bool,
    pub auto_start_proxy_on_launch: bool,
    pub auto_check_updates: bool,
    pub verbose_logs: bool,
}

impl Default for SystemConfig {
    fn default() -> Self {
        Self {
            autostart: false,
            start_minimized: false,
            minimize_to_tray: true,
            auto_start_proxy_on_launch: false,
            auto_check_updates: true,
            verbose_logs: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DesktopConfig {
    /// Active top-level tab/mode: "MTPROTO" | "SOCKS5" | "VPN"
    pub active_mode: String,
    /// Last proxy protocol ("MTPROTO" | "SOCKS5") so home & telegram connect remain unambiguous
    pub proxy_mode: String,
    /// Local loopback binding by default (127.0.0.1); explicit toggle allows LAN bind (0.0.0.0)
    pub allow_lan_proxy: bool,
    pub mtproto_port: u16,
    pub socks5_port: u16,
    /// 1 = Flowseal Anycast CDN (default), 0 = Personal Cloudflare Worker WSS
    pub socks5_uplink_mode: i32,
    pub socks5_optimistic: bool,
    /// false = Flowseal Anycast CDN (default), true = Personal Cloudflare Worker WSS
    pub use_worker_mtproto: bool,
    pub cf_proxy_enabled: bool,
    pub cf_worker_domain: String,
    pub active_worker_id_mtproto: Option<String>,
    pub active_worker_id_socks5: Option<String>,
    pub custom_workers: Vec<WorkerProfile>,
    pub secret_hex: String,
    pub tls_enabled: bool,
    #[serde(default)]
    pub upstream_tls_enabled: bool,
    pub fake_tls_domain: String,
    pub socks5_username: String,
    /// Cleartext in-memory while loaded, stored encrypted in DPAPI (`socks5_password_dpapi_b64`)
    #[serde(default)]
    pub socks5_password: String,
    #[serde(default)]
    pub socks5_password_dpapi_b64: Option<String>,
    pub speed_preset: String, // "AUTO" | "ECO" | "BALANCED" | "TURBO" | "ULTRA"
    pub mtproto_standby_per_slot: i32,
    pub buffer_size_bytes: i32,
    pub tcp_no_delay: bool,
    pub dial_throttling: bool,
    pub tls_fingerprint_profile: String, // "chrome155" | "random" | "default"
    pub tls_record_padding: bool,
    pub tls_client_hello_split: bool,
    pub tls_split_all_domains: bool,
    pub ws_http_fallback: bool,
    /// 0 = Default, 1 = Flowseal 220 (default), 2 = Passthrough
    pub media_gateway_mode: i32,
    pub socks5_safe_media_handshake: bool,
    pub media_cdn_stripe: bool,
    pub flowseal_per_dc_enabled: bool,
    pub flowseal_dc_domains: HashMap<u8, String>,
    pub ipv6_only_network: bool,
    #[serde(default = "default_auto_pilot_mode")]
    pub auto_pilot_mode: i32,
    #[serde(default = "default_doh_mode")]
    pub doh_mode: String,
    #[serde(default = "default_tls_split_mode")]
    pub tls_split_mode: String,
    #[serde(default = "default_tls_split_delay_ms")]
    pub tls_split_delay_ms: i32,
    #[serde(default)]
    pub tls_record_fragment: bool,
    #[serde(default)]
    pub tcp_mss_bytes: i32,
    #[serde(default = "default_zombie_pool_max_age_secs")]
    pub zombie_pool_max_age_secs: i32,
    pub masque: MasqueStartConfig,
    pub appearance: AppearanceConfig,
    pub system: SystemConfig,
    pub schedule: ScheduleRuleConfig,
    #[serde(default)]
    pub ignored_update_tag: Option<String>,
}

impl Default for DesktopConfig {
    fn default() -> Self {
        Self {
            active_mode: "MTPROTO".to_owned(),
            proxy_mode: "MTPROTO".to_owned(),
            allow_lan_proxy: false,
            mtproto_port: 10443,
            socks5_port: 10888,
            socks5_uplink_mode: 1,
            socks5_optimistic: true,
            use_worker_mtproto: false,
            cf_proxy_enabled: true,
            cf_worker_domain: String::new(),
            active_worker_id_mtproto: None,
            active_worker_id_socks5: None,
            custom_workers: Vec::new(),
            secret_hex: generate_random_secret_hex(),
            tls_enabled: true,
            upstream_tls_enabled: false,
            fake_tls_domain: "www.google.com".to_owned(),
            socks5_username: String::new(),
            socks5_password: String::new(),
            socks5_password_dpapi_b64: None,
            speed_preset: "AUTO".to_owned(),
            mtproto_standby_per_slot: 2,
            buffer_size_bytes: 0,
            tcp_no_delay: true,
            dial_throttling: true,
            tls_fingerprint_profile: "chrome".to_owned(),
            tls_record_padding: true,
            tls_client_hello_split: true,
            tls_split_all_domains: false,
            ws_http_fallback: true,
            media_gateway_mode: 1,
            socks5_safe_media_handshake: true,
            media_cdn_stripe: true,
            flowseal_per_dc_enabled: false,
            flowseal_dc_domains: HashMap::new(),
            ipv6_only_network: false,
            auto_pilot_mode: default_auto_pilot_mode(),
            doh_mode: default_doh_mode(),
            tls_split_mode: default_tls_split_mode(),
            tls_split_delay_ms: default_tls_split_delay_ms(),
            tls_record_fragment: false,
            tcp_mss_bytes: 0,
            zombie_pool_max_age_secs: default_zombie_pool_max_age_secs(),
            masque: MasqueStartConfig::default(),
            appearance: AppearanceConfig::default(),
            system: SystemConfig::default(),
            schedule: ScheduleRuleConfig::default(),
            ignored_update_tag: None,
        }
    }
}

impl DesktopConfig {
    pub fn bind_host(&self) -> &'static str {
        if self.allow_lan_proxy {
            "0.0.0.0"
        } else {
            "127.0.0.1"
        }
    }

    pub fn effective_worker_domain(&self) -> String {
        let mode_is_socks5 = self.proxy_mode.eq_ignore_ascii_case("SOCKS5");
        let selected_id = if mode_is_socks5 {
            self.active_worker_id_socks5.as_deref()
        } else {
            self.active_worker_id_mtproto.as_deref()
        };
        if let Some(id) = selected_id {
            if let Some(w) = self.custom_workers.iter().find(|w| w.id == id) {
                let d = sanitize_domain(&w.domain);
                if !d.is_empty() {
                    return d;
                }
            }
        }
        sanitize_domain(&self.cf_worker_domain)
    }

    pub fn formatted_mtproto_secret(&self) -> String {
        let raw = clean_hex_32(&self.secret_hex);
        if self.tls_enabled {
            let domain = if self.fake_tls_domain.trim().is_empty() {
                "www.google.com"
            } else {
                self.fake_tls_domain.trim()
            };
            let dom_hex: String = domain
                .as_bytes()
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect();
            format!("ee{raw}{dom_hex}")
        } else {
            format!("dd{raw}")
        }
    }

    pub fn mtproto_link(&self) -> String {
        self.mtproto_link_for_port(self.mtproto_port)
    }

    pub fn mtproto_link_for_port(&self, port: u16) -> String {
        let secret = self.formatted_mtproto_secret();
        format!("tg://proxy?server=127.0.0.1&port={port}&secret={secret}")
    }

    pub fn socks5_link(&self) -> String {
        self.socks5_link_for_port(self.socks5_port)
    }

    pub fn socks5_link_for_port(&self, port: u16) -> String {
        let base = format!("tg://socks?server=127.0.0.1&port={port}");
        if !self.socks5_username.trim().is_empty() {
            format!(
                "{base}&user={}&pass={}",
                url_encode(self.socks5_username.trim()),
                url_encode(self.socks5_password.trim())
            )
        } else {
            base
        }
    }
}

pub fn resolve_data_dir(exe_dir: Option<&Path>, appdata_dir: Option<&Path>) -> PathBuf {
    if let Some(dir) = exe_dir {
        if dir.join("portable.flag").is_file() {
            let local_data = dir.join("data");
            if fs::create_dir_all(&local_data).is_ok() {
                let probe = local_data.join(".write_probe");
                if fs::write(&probe, b"1").is_ok() {
                    let _ = fs::remove_file(&probe);
                    return local_data;
                }
            }
        }
    }
    let base = appdata_dir
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from(r"C:\ProgramData"));
    base.join("MirrlyProxy")
}

pub fn data_dir() -> PathBuf {
    let exe_dir = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(Path::to_path_buf));
    let appdata = std::env::var_os("APPDATA").map(PathBuf::from);
    resolve_data_dir(exe_dir.as_deref(), appdata.as_deref())
}

pub fn config_path(dir: &Path) -> PathBuf {
    dir.join("config.json")
}

pub fn load_config(dir: &Path) -> DesktopConfig {
    let path = config_path(dir);
    let Ok(raw) = fs::read_to_string(&path) else {
        let cfg = DesktopConfig::default();
        let _ = save_config(dir, &cfg);
        return cfg;
    };
    let mut cfg: DesktopConfig = serde_json::from_str(&raw).unwrap_or_default();
    normalize_loaded_config(&mut cfg);
    if cfg.secret_hex.trim().len() < 32 {
        cfg.secret_hex = generate_random_secret_hex();
    }
    if let Some(b64) = cfg.socks5_password_dpapi_b64.as_deref() {
        if let Ok(cipher) = base64_decode(b64) {
            if let Ok(plain) = dpapi::unprotect_bytes(&cipher, SECRET_ENTROPY) {
                if let Ok(s) = std::str::from_utf8(&plain) {
                    cfg.socks5_password = s.to_owned();
                }
            }
        }
    }
    cfg
}

pub fn normalize_loaded_config(cfg: &mut DesktopConfig) {
    let fp = cfg.tls_fingerprint_profile.trim().to_ascii_lowercase();
    cfg.tls_fingerprint_profile = match fp.as_str() {
        "firefox" => "firefox".to_owned(),
        "safari" => "safari".to_owned(),
        "ios" => "ios".to_owned(),
        "random" | "randomized" => "randomized".to_owned(),
        _ => "chrome".to_owned(),
    };

    let m = &mut cfg.masque;
    let tr = m.transport.trim().to_ascii_lowercase();
    m.transport = match tr.as_str() {
        "h3" | "http3" => "http3".to_owned(),
        "h2" | "http2" => "http2".to_owned(),
        _ => "auto".to_owned(),
    };
    let cc = m.congestion_control.trim().to_ascii_lowercase();
    m.congestion_control = match cc.as_str() {
        "bbr" | "bbr2" => "bbr".to_owned(),
        "cubic" => "cubic".to_owned(),
        "reno" => "reno".to_owned(),
        _ => "bbr3".to_owned(),
    };
    let ep = m.endpoint_mode.trim().to_ascii_lowercase();
    m.endpoint_mode = if ep == "custom" {
        "custom".to_owned()
    } else {
        "automatic".to_owned()
    };
    let dns = m.dns_mode.trim().to_ascii_lowercase();
    m.dns_mode = match dns.as_str() {
        "comss" => "comss".to_owned(),
        "google" => "google".to_owned(),
        "quad9" => "quad9".to_owned(),
        "custom" => "custom".to_owned(),
        _ => "cloudflare".to_owned(),
    };
    let ip = m.ip_policy.trim().to_ascii_lowercase();
    m.ip_policy = match ip.as_str() {
        "prefer_ipv4" | "preferipv4" => "prefer_ipv4".to_owned(),
        "prefer_ipv6" | "preferipv6" => "prefer_ipv6".to_owned(),
        "ipv4" | "ipv4_only" | "ipv4only" => "ipv4_only".to_owned(),
        "ipv6" | "ipv6_only" | "ipv6only" => "ipv6_only".to_owned(),
        _ => "auto".to_owned(),
    };
    let mfp = m.tls_fingerprint.trim().to_ascii_lowercase();
    m.tls_fingerprint = match mfp.as_str() {
        "none" | "native" | "default" | "standard" => "native".to_owned(),
        _ => "chrome155".to_owned(),
    };
}

pub fn save_config(dir: &Path, cfg: &DesktopConfig) -> Result<(), String> {
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut disk_cfg = cfg.clone();
    if !disk_cfg.socks5_password.is_empty() {
        let encrypted =
            dpapi::protect_bytes(disk_cfg.socks5_password.as_bytes(), SECRET_ENTROPY)
                .map_err(|e| e.to_string())?;
        disk_cfg.socks5_password_dpapi_b64 = Some(base64_encode(&encrypted));
        disk_cfg.socks5_password.zeroize();
    } else {
        disk_cfg.socks5_password_dpapi_b64 = None;
    }

    let path = config_path(dir);
    let tmp = dir.join("config.json.tmp");
    let data = serde_json::to_vec_pretty(&disk_cfg).map_err(|e| e.to_string())?;
    fs::write(&tmp, data).map_err(|e| e.to_string())?;
    fs::rename(&tmp, &path).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn generate_random_secret_hex() -> String {
    let mut bytes = [0_u8; 16];
    let _ = getrandom::getrandom(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn clean_hex_32(input: &str) -> String {
    let mut s = input.trim().to_ascii_lowercase();
    if let Some(rest) = s.strip_prefix("0x") {
        s = rest.to_owned();
    }
    if s.len() >= 34 && (s.starts_with("dd") || s.starts_with("ee")) {
        s = s[2..].to_owned();
    }
    let hex_only: String = s.chars().filter(|c| c.is_ascii_hexdigit()).collect();
    if hex_only.len() >= 32 {
        hex_only[..32].to_owned()
    } else {
        format!("{hex_only:0>32}")
    }
}

pub fn sanitize_domain(raw: &str) -> String {
    let s = raw
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("wss://")
        .trim_start_matches("ws://");
    s.split('/').next().unwrap_or("").trim().to_owned()
}

fn base64_encode(bytes: &[u8]) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

fn base64_decode(s: &str) -> Result<Vec<u8>, base64::DecodeError> {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD.decode(s)
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpapi_roundtrip_and_links() {
        let dir = std::env::temp_dir().join(format!("mirrly-cfg-test-{}", uuid::Uuid::new_v4()));
        let mut cfg = DesktopConfig::default();
        cfg.socks5_username = "alice".to_owned();
        cfg.socks5_password = "s3cr3t!Password".to_owned();
        cfg.secret_hex = "0123456789abcdef0123456789abcdef".to_owned();

        save_config(&dir, &cfg).expect("save config");
        let on_disk = fs::read_to_string(config_path(&dir)).expect("read json");
        assert!(!on_disk.contains("s3cr3t!Password"));

        let loaded = load_config(&dir);
        assert_eq!(loaded.socks5_password, "s3cr3t!Password");
        assert!(loaded.mtproto_link().starts_with("tg://proxy?server=127.0.0.1&port=10443&secret=ee0123456789abcdef0123456789abcdef"));
        assert_eq!(loaded.socks5_link(), "tg://socks?server=127.0.0.1&port=10888&user=alice&pass=s3cr3t%21Password");
        assert!(loaded.mtproto_link_for_port(10999).starts_with("tg://proxy?server=127.0.0.1&port=10999&secret=ee0123456789abcdef0123456789abcdef"));
        assert_eq!(loaded.socks5_link_for_port(10998), "tg://socks?server=127.0.0.1&port=10998&user=alice&pass=s3cr3t%21Password");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn sanitize_domain_strips_scheme_and_path() {
        assert_eq!(sanitize_domain("https://worker.example.workers.dev/ws"), "worker.example.workers.dev");
        assert_eq!(sanitize_domain("  wss://pclead.co.uk/  "), "pclead.co.uk");
    }

    #[test]
    fn legacy_config_with_acoustic_enabled_deserializes_cleanly() {
        let mut val = serde_json::to_value(DesktopConfig::default()).expect("serialize default");
        val["system"]["acousticEnabled"] = serde_json::Value::Bool(true);
        let decoded: DesktopConfig = serde_json::from_value(val).expect("deserialize legacy config");
        assert!(decoded.system.minimize_to_tray);
    }

    #[test]
    fn normalize_loaded_config_maps_legacy_values_and_separates_tls() {
        let mut cfg = DesktopConfig::default();
        assert!(cfg.tls_enabled);
        assert!(!cfg.upstream_tls_enabled);

        cfg.tls_fingerprint_profile = "random".to_owned();
        cfg.masque.transport = "H2".to_owned();
        cfg.masque.congestion_control = "CUBIC".to_owned();
        cfg.masque.endpoint_mode = "CUSTOM".to_owned();
        cfg.masque.dns_mode = "CUSTOM".to_owned();
        cfg.masque.ip_policy = "IPV6".to_owned();
        cfg.masque.tls_fingerprint = "NONE".to_owned();

        normalize_loaded_config(&mut cfg);
        assert_eq!(cfg.tls_fingerprint_profile, "randomized");
        assert_eq!(cfg.masque.transport, "http2");
        assert_eq!(cfg.masque.congestion_control, "cubic");
        assert_eq!(cfg.masque.endpoint_mode, "custom");
        assert_eq!(cfg.masque.dns_mode, "custom");
        assert_eq!(cfg.masque.ip_policy, "ipv6_only");
        assert_eq!(cfg.masque.tls_fingerprint, "native");
    }

    #[test]
    fn resolve_data_dir_prefers_local_data_when_portable_flag_present() {
        let root = std::env::temp_dir().join(format!("mirrly-portable-test-{}", uuid::Uuid::new_v4()));
        let exe_dir = root.join("app");
        let appdata_dir = root.join("appdata");
        fs::create_dir_all(&exe_dir).expect("create exe dir");
        fs::create_dir_all(&appdata_dir).expect("create appdata dir");

        assert_eq!(
            resolve_data_dir(Some(&exe_dir), Some(&appdata_dir)),
            appdata_dir.join("MirrlyProxy")
        );

        fs::write(exe_dir.join("portable.flag"), b"").expect("write portable flag");
        assert_eq!(
            resolve_data_dir(Some(&exe_dir), Some(&appdata_dir)),
            exe_dir.join("data")
        );
        assert!(exe_dir.join("data").is_dir());

        let _ = fs::remove_dir_all(root);
    }
}

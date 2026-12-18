//! Unified application state, background supervisors, and dashboard DTOs.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
};

use mirrly_masque::controller::{MasqueController, MasqueStatusSnapshot};
use mirrly_snake::SnakeEngine;
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::{
    cloudflare::CloudflareManager,
    config::{self, DesktopConfig},
    engine::{ProxyEngineController, ProxyStatsSnapshot},
    history::SessionHistoryStore,
    logs,
    timer_schedule::{ScheduleAction, ScheduleTracker, SleepTimerManager, SleepTimerState},
    updater::UpdateCheckResult,
    windows_os,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DashboardSnapshot {
    pub config: DesktopConfig,
    pub proxy: ProxyStatsSnapshot,
    pub masque: MasqueStatusSnapshot,
    pub timer: SleepTimerState,
    pub dwm_accent_hex: String,
    pub version: String,
    pub app_data_dir: String,
}

pub struct AppState {
    pub data_dir: PathBuf,
    pub config: Mutex<DesktopConfig>,
    pub proxy: ProxyEngineController,
    pub masque: MasqueController,
    pub history: Mutex<SessionHistoryStore>,
    pub cloudflare: Arc<CloudflareManager>,
    pub timer: Arc<SleepTimerManager>,
    pub schedule_tracker: ScheduleTracker,
    pub snake: Mutex<SnakeEngine>,
    pub dwm_accent: Mutex<String>,
    pub last_update: Mutex<Option<UpdateCheckResult>>,
}

impl AppState {
    pub fn initialize() -> Arc<Self> {
        let dir = config::data_dir();
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join("wallpapers"));
        let cfg = config::load_config(&dir);
        let cache_dir = dir.join("cf_cache");
        let proxy = ProxyEngineController::new(&cache_dir);
        let masque = MasqueController::new(dir.clone());
        let history = SessionHistoryStore::load(&dir);
        let cloudflare = Arc::new(CloudflareManager::new(dir.clone()));
        let dwm = windows_os::read_windows_dwm_accent_hex();

        let _ = windows_os::set_autostart(cfg.system.autostart);
        logs::log_info("AppState", "Mirrly TG Proxy desktop state initialized");

        Arc::new(Self {
            data_dir: dir,
            config: Mutex::new(cfg),
            proxy,
            masque,
            history: Mutex::new(history),
            cloudflare,
            timer: Arc::new(SleepTimerManager::default()),
            schedule_tracker: ScheduleTracker::default(),
            snake: Mutex::new(SnakeEngine::new(20, 30)),
            dwm_accent: Mutex::new(dwm),
            last_update: Mutex::new(None),
        })
    }

    pub fn snapshot(&self) -> DashboardSnapshot {
        let cfg = self.config.lock().expect("cfg").clone();
        let proxy = self.proxy.snapshot(&cfg);
        let masque = self.masque.snapshot();
        let timer = self.timer.state();
        let dwm = self.dwm_accent.lock().expect("dwm").clone();

        if proxy.running {
            let mut h = self.history.lock().expect("hist");
            h.update_active(
                proxy.rx_bytes,
                proxy.tx_bytes,
                proxy.rx_rate_bps + proxy.tx_rate_bps,
                proxy.active_conns as u32,
            );
        } else if masque.phase == "connected" {
            let mut h = self.history.lock().expect("hist");
            h.update_active(
                masque.rx_bytes,
                masque.tx_bytes,
                masque.rx_rate_bps + masque.tx_rate_bps,
                1,
            );
        }

        DashboardSnapshot {
            config: cfg,
            proxy,
            masque,
            timer,
            dwm_accent_hex: dwm,
            version: env!("CARGO_PKG_VERSION").to_owned(),
            app_data_dir: self.data_dir.to_string_lossy().into_owned(),
        }
    }

    pub fn start_proxy_sync(&self) -> Result<ProxyStatsSnapshot, String> {
        let cfg = self.config.lock().expect("cfg").clone();
        let snap = self.proxy.start(&cfg)?;
        let mode = snap.mode.clone();
        if snap.port > 0 {
            let mut g = self.config.lock().expect("cfg");
            let mut changed = false;
            if snap.mode == "SOCKS5" && g.socks5_port != snap.port {
                g.socks5_port = snap.port;
                changed = true;
            } else if snap.mode != "SOCKS5" && g.mtproto_port != snap.port {
                g.mtproto_port = snap.port;
                changed = true;
            }
            if changed {
                let _ = config::save_config(&self.data_dir, &g);
            }
        }
        self.history
            .lock()
            .expect("hist")
            .begin_session(&mode, &cfg.speed_preset);
        Ok(snap)
    }

    pub fn stop_proxy_sync(&self) {
        if self.proxy.is_running() {
            let cfg = self.config.lock().expect("cfg").clone();
            let snap = self.proxy.snapshot(&cfg);
            let mut h = self.history.lock().expect("hist");
            h.update_active(
                snap.rx_bytes,
                snap.tx_bytes,
                snap.rx_rate_bps + snap.tx_rate_bps,
                snap.active_conns as u32,
            );
            h.finish_active("COMPLETED");
            self.proxy.stop();
        }
    }
}

pub fn spawn_background_supervisors(app: AppHandle) {
    tauri::async_runtime::spawn(async move {
        let state = app.state::<Arc<AppState>>().inner().clone();
        let auto_start_proxy = {
            let cfg = state.config.lock().expect("cfg");
            cfg.system.auto_start_proxy_on_launch && cfg.active_mode != "VPN"
        };
        if auto_start_proxy {
            let _ = state.start_proxy_sync();
        }

        let mut tick_count = 0_u32;
        let mut interval = tokio::time::interval(std::time::Duration::from_secs(1));
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        loop {
            interval.tick().await;
            tick_count = tick_count.wrapping_add(1);

            if tick_count % 2 == 0 {
                crate::tray::sync_tray_tooltip(&app, &state);
            }

            if state.timer.tick_one_second() {
                logs::log_info("SleepTimer", "Sleep timer expired; disconnecting active sessions");
                state.stop_proxy_sync();
                let _ = state.masque.stop().await;
            }

            if tick_count % 15 == 0 {
                let (sched, active_mode) = {
                    let g = state.config.lock().expect("cfg");
                    (g.schedule.clone(), g.active_mode.clone())
                };
                match state.schedule_tracker.check_now(&sched) {
                    ScheduleAction::Start => {
                        logs::log_info("Schedule", "Scheduled start triggered");
                        if active_mode == "VPN" {
                            let cfg = state.config.lock().expect("cfg").masque.clone();
                            let _ = state.masque.start(cfg).await;
                        } else {
                            let _ = state.start_proxy_sync();
                        }
                    }
                    ScheduleAction::Stop => {
                        logs::log_info("Schedule", "Scheduled stop triggered");
                        state.stop_proxy_sync();
                        let _ = state.masque.stop().await;
                    }
                    ScheduleAction::None => {}
                }
            }
        }
    });
}

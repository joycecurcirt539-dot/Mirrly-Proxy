//! Proxy and VPN session history persisted to JSON.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

const MAX_HISTORY_ITEMS: usize = 100;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionRecord {
    pub id: String,
    pub start_time_ms: u64,
    pub end_time_ms: u64,
    pub bytes_received: u64,
    pub bytes_sent: u64,
    pub peak_speed_bps: u64,
    pub max_connections: u32,
    pub preset_name: String,
    pub status: String, // "ACTIVE" | "COMPLETED" | "INTERRUPTED"
    pub mode: String,   // "MTPROTO" | "SOCKS5" | "VPN"
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

pub struct SessionHistoryStore {
    path: PathBuf,
    records: Vec<SessionRecord>,
    active_id: Option<String>,
}

impl SessionHistoryStore {
    pub fn load(data_dir: &Path) -> Self {
        let path = data_dir.join("history.json");
        let mut records: Vec<SessionRecord> = fs::read_to_string(&path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();

        let mut modified = false;
        for rec in &mut records {
            if rec.status == "ACTIVE" {
                rec.status = "INTERRUPTED".to_owned();
                if rec.end_time_ms == 0 {
                    rec.end_time_ms = now_ms();
                }
                modified = true;
            }
        }
        let store = Self {
            path,
            records,
            active_id: None,
        };
        if modified {
            let _ = store.save();
        }
        store
    }

    pub fn list(&self) -> &[SessionRecord] {
        &self.records
    }

    pub fn begin_session(&mut self, mode: &str, preset: &str) -> String {
        self.finish_active("COMPLETED");
        let id = Uuid::new_v4().to_string();
        let rec = SessionRecord {
            id: id.clone(),
            start_time_ms: now_ms(),
            end_time_ms: 0,
            bytes_received: 0,
            bytes_sent: 0,
            peak_speed_bps: 0,
            max_connections: 0,
            preset_name: preset.to_owned(),
            status: "ACTIVE".to_owned(),
            mode: mode.to_owned(),
        };
        self.records.insert(0, rec);
        self.records.truncate(MAX_HISTORY_ITEMS);
        self.active_id = Some(id.clone());
        let _ = self.save();
        id
    }

    pub fn update_active(
        &mut self,
        rx_bytes: u64,
        tx_bytes: u64,
        speed_bps: u64,
        active_connections: u32,
    ) {
        let Some(id) = self.active_id.as_deref() else {
            return;
        };
        if let Some(rec) = self.records.iter_mut().find(|r| r.id == id) {
            rec.bytes_received = rx_bytes;
            rec.bytes_sent = tx_bytes;
            if speed_bps > rec.peak_speed_bps {
                rec.peak_speed_bps = speed_bps;
            }
            if active_connections > rec.max_connections {
                rec.max_connections = active_connections;
            }
        }
    }

    pub fn finish_active(&mut self, status: &str) {
        let Some(id) = self.active_id.take() else {
            return;
        };
        if let Some(rec) = self.records.iter_mut().find(|r| r.id == id) {
            rec.status = status.to_owned();
            rec.end_time_ms = now_ms();
        }
        let _ = self.save();
    }

    pub fn clear(&mut self) {
        self.records.retain(|r| r.status == "ACTIVE");
        let _ = self.save();
    }

    fn save(&self) -> Result<(), String> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let bytes = serde_json::to_vec_pretty(&self.records).map_err(|e| e.to_string())?;
        fs::write(&self.path, bytes).map_err(|e| e.to_string())
    }
}

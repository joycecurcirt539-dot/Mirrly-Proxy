//! In-memory ring log buffer and native mirrlyengine log callback adapter.

use std::{
    collections::VecDeque,
    ffi::CStr,
    fs,
    os::raw::{c_char, c_int, c_void},
    path::Path,
    sync::{Arc, Mutex, OnceLock},
};

use chrono::Local;
use serde::{Deserialize, Serialize};

const MAX_LOG_ENTRIES: usize = 2000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    pub id: u64,
    pub timestamp: String,
    pub level: String, // "D" | "I" | "W" | "E"
    pub tag: String,
    pub message: String,
}

#[derive(Default)]
struct LogStoreInner {
    next_id: u64,
    entries: VecDeque<LogEntry>,
}

static GLOBAL_LOGS: OnceLock<Arc<Mutex<LogStoreInner>>> = OnceLock::new();

fn store() -> &'static Arc<Mutex<LogStoreInner>> {
    GLOBAL_LOGS.get_or_init(|| Arc::new(Mutex::new(LogStoreInner::default())))
}

pub fn push_log(level: &str, tag: &str, message: &str) {
    let ts = Local::now().format("%H:%M:%S%.3f").to_string();
    if let Ok(mut guard) = store().lock() {
        let id = guard.next_id + 1;
        guard.next_id = id;
        if guard.entries.len() >= MAX_LOG_ENTRIES {
            guard.entries.pop_front();
        }
        guard.entries.push_back(LogEntry {
            id,
            timestamp: ts,
            level: level.to_owned(),
            tag: tag.to_owned(),
            message: message.to_owned(),
        });
    }
}

pub fn log_info(tag: &str, msg: &str) {
    push_log("I", tag, msg);
}

pub fn log_warn(tag: &str, msg: &str) {
    push_log("W", tag, msg);
}

pub fn log_error(tag: &str, msg: &str) {
    push_log("E", tag, msg);
}

pub fn get_logs(level_filter: Option<&str>, query: Option<&str>, limit: usize) -> Vec<LogEntry> {
    let lvl = level_filter.map(str::trim).filter(|s| !s.is_empty() && *s != "ALL");
    let q = query
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_ascii_lowercase);
    let max_items = limit.clamp(1, MAX_LOG_ENTRIES);

    if let Ok(guard) = store().lock() {
        let filtered: Vec<LogEntry> = guard
            .entries
            .iter()
            .rev()
            .filter(|entry| lvl.is_none_or(|f| entry.level.eq_ignore_ascii_case(f)))
            .filter(|entry| {
                q.as_ref().is_none_or(|needle| {
                    entry.tag.to_ascii_lowercase().contains(needle)
                        || entry.message.to_ascii_lowercase().contains(needle)
                })
            })
            .take(max_items)
            .cloned()
            .collect();
        filtered.into_iter().rev().collect()
    } else {
        Vec::new()
    }
}

pub fn clear_logs() {
    if let Ok(mut guard) = store().lock() {
        guard.entries.clear();
    }
}

pub fn export_logs_text(path: &Path) -> Result<usize, String> {
    let items = get_logs(None, None, MAX_LOG_ENTRIES);
    let mut out = String::with_capacity(items.len() * 80);
    for e in &items {
        out.push_str(&format!("[{} {} {}] {}\n", e.timestamp, e.level, e.tag, e.message));
    }
    fs::write(path, out).map_err(|e| e.to_string())?;
    Ok(items.len())
}

pub extern "C" fn native_engine_log_callback(
    level: c_int,
    c_msg: *const c_char,
    _user_data: *mut c_void,
) {
    if c_msg.is_null() {
        return;
    }
    // SAFETY: mirrlyengine passes a NUL-terminated UTF-8 C string for the callback duration.
    let msg = unsafe { CStr::from_ptr(c_msg) }.to_string_lossy();
    let lvl = map_native_log_level(level);
    push_log(lvl, "mirrlyengine", &msg);
}

fn map_native_log_level(level: c_int) -> &'static str {
    // Matches mirrlyengine::platform::LogLevel: 0=Info, 1=Warn, 2=Error, 3=Debug
    match level {
        0 => "I",
        1 => "W",
        2 => "E",
        _ => "D",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_log_level_matches_mirrlyengine_enum() {
        assert_eq!(map_native_log_level(0), "I");
        assert_eq!(map_native_log_level(1), "W");
        assert_eq!(map_native_log_level(2), "E");
        assert_eq!(map_native_log_level(3), "D");
    }
}

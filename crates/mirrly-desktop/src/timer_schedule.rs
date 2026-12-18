//! Sleep Timer countdown & Schedule automation manager.

use std::sync::{Arc, Mutex};

use chrono::{Datelike, Local, Timelike};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SleepTimerState {
    pub active: bool,
    pub total_seconds: u64,
    pub remaining_seconds: u64,
}

#[derive(Default)]
pub struct SleepTimerManager {
    inner: Mutex<SleepTimerState>,
}

impl SleepTimerManager {
    pub fn state(&self) -> SleepTimerState {
        self.inner.lock().expect("timer lock").clone()
    }

    pub fn set_minutes(&self, minutes: u64) -> SleepTimerState {
        let secs = minutes.saturating_mul(60);
        let mut g = self.inner.lock().expect("timer lock");
        *g = SleepTimerState {
            active: secs > 0,
            total_seconds: secs,
            remaining_seconds: secs,
        };
        g.clone()
    }

    pub fn cancel(&self) -> SleepTimerState {
        let mut g = self.inner.lock().expect("timer lock");
        *g = SleepTimerState::default();
        g.clone()
    }

    /// Ticks by 1 second. Returns `true` strictly at the moment countdown hits zero.
    pub fn tick_one_second(&self) -> bool {
        let mut g = self.inner.lock().expect("timer lock");
        if !g.active {
            return false;
        }
        if g.remaining_seconds <= 1 {
            *g = SleepTimerState::default();
            return true;
        }
        g.remaining_seconds -= 1;
        false
    }
}

#[derive(Default)]
pub struct ScheduleTracker {
    last_checked_minute_key: Mutex<Option<(u32, u32)>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScheduleAction {
    None,
    Start,
    Stop,
}

impl ScheduleTracker {
    pub fn check_now(
        &self,
        rule: &crate::config::ScheduleRuleConfig,
    ) -> ScheduleAction {
        if !rule.enabled {
            return ScheduleAction::None;
        }
        let now = Local::now();
        let weekday_bit = 1_u8 << now.weekday().num_days_from_monday();
        if (rule.days_mask & weekday_bit) == 0 {
            return ScheduleAction::None;
        }
        let hour = now.hour() as u8;
        let min = now.minute() as u8;
        let minute_key = (now.ordinal(), u32::from(hour) * 60 + u32::from(min));
        let mut last = self.last_checked_minute_key.lock().expect("sched lock");
        if *last == Some(minute_key) {
            return ScheduleAction::None;
        }
        *last = Some(minute_key);

        if rule.auto_start_enabled && hour == rule.start_hour && min == rule.start_minute {
            return ScheduleAction::Start;
        }
        if rule.auto_stop_enabled && hour == rule.stop_hour && min == rule.stop_minute {
            return ScheduleAction::Stop;
        }
        ScheduleAction::None
    }
}

pub type SharedTimer = Arc<SleepTimerManager>;

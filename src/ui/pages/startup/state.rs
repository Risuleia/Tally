use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};

use crate::types::TableState;
use crate::ui::components::table::TableScroll;
use crate::win::actions::startup::StartupStatus;
use crate::win::sampler::ProcessSample;
use crate::win::startup::StartupImpact;

use super::columns::{DEFAULT_STARTUP_COL_MASK, STARTUP_COLUMN_COUNT, StartupColumn};
use super::model::{StartupItem, is_running};

pub struct StartupState {
    pub table: TableState<StartupColumn, STARTUP_COLUMN_COUNT>,
    pub scroll: TableScroll,
    pub items: Vec<StartupItem>,
    pub selected: Option<u64>,
}

impl Default for StartupState {
    fn default() -> Self {
        Self {
            table: TableState::new(DEFAULT_STARTUP_COL_MASK, StartupColumn::Name),
            scroll: TableScroll::default(),
            items: Vec::new(),
            selected: None,
        }
    }
}

impl StartupState {
    pub fn apply_snapshot(&mut self, items: &mut Vec<StartupItem>) {
        std::mem::swap(&mut self.items, items);
        if let Some(sel) = self.selected {
            if !self.items.iter().any(|it| it.id == sel) {
                self.selected = None;
            }
        }
    }

    pub fn select(&mut self, id: u64) {
        self.selected = Some(id);
    }

    pub fn sync_running(&mut self, samples: &[ProcessSample]) {
        for item in &mut self.items {
            item.running_now = is_running(&item.target_path, &item.exe_name, samples);
        }
    }

    pub fn set_item_status(&mut self, id: u64, status: StartupStatus) {
        if let Some(item) = self.items.iter_mut().find(|it| it.id == id) {
            item.status = status;
            match status {
                StartupStatus::Enabled => {
                    item.impact = StartupImpact::NotMeasured;
                    item.disabled_filetime = None;
                    item.disabled_time_label.clear();
                }
                StartupStatus::Disabled => {
                    item.impact = StartupImpact::None;
                    let (ft, label) = now_disabled_time();
                    item.disabled_filetime = Some(ft);
                    item.disabled_time_label = label;
                }
            }
        }
    }
}

fn now_disabled_time() -> (u64, String) {
    let ft = unsafe { GetSystemTimeAsFileTime() };
    let ft_u64 = ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64);
    let mut utc = Default::default();
    let mut local = Default::default();
    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() {
            return (ft_u64, String::new());
        }
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            local = utc;
        }
    }
    let label = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
    );
    (ft_u64, label)
}

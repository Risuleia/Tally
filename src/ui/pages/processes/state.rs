use std::collections::HashSet;

use crate::sys::classify::ProcessGroup;
use crate::types::TableState;
use crate::ui::components::table::TableScroll;
use crate::win::sampler::ProcessSample;

use super::columns::{DEFAULT_PROCESS_COL_MASK, PROCESS_COLUMN_COUNT, ProcessColumn};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SelectedTarget {
    Group(u64),
    Pid(u32),
}

pub struct ProcessesState {
    pub table: TableState<ProcessColumn, PROCESS_COLUMN_COUNT>,
    pub scroll: TableScroll,
    pub samples: Vec<ProcessSample>,
    pub groups: Vec<ProcessGroup>,
    pub expanded_groups: HashSet<u64>,
    pub selected: Option<SelectedTarget>,
}

impl Default for ProcessesState {
    fn default() -> Self {
        Self {
            table: TableState::new(DEFAULT_PROCESS_COL_MASK, ProcessColumn::Cpu),
            scroll: TableScroll::default(),
            samples: Vec::new(),
            groups: Vec::new(),
            expanded_groups: HashSet::new(),
            selected: None,
        }
    }
}

impl ProcessesState {
    pub fn apply_snapshot(
        &mut self,
        samples: &mut Vec<ProcessSample>,
        groups: &mut Vec<ProcessGroup>,
    ) {
        std::mem::swap(&mut self.samples, samples);
        std::mem::swap(&mut self.groups, groups);
    }

    pub fn is_expanded(&self, group_key: u64) -> bool {
        self.expanded_groups.contains(&group_key)
    }

    pub fn toggle_expanded(&mut self, group_key: u64) -> bool {
        if self.expanded_groups.insert(group_key) {
            true
        } else {
            self.expanded_groups.remove(&group_key);
            false
        }
    }

    pub fn select_group(&mut self, group_key: u64) {
        self.selected = Some(SelectedTarget::Group(group_key));
    }

    pub fn select_pid(&mut self, pid: u32) {
        self.selected = Some(SelectedTarget::Pid(pid));
    }
}

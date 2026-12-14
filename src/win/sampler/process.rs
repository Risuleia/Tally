use std::collections::HashMap;
use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    GetPriorityClass, GetProcessInformation, IDLE_PRIORITY_CLASS, OpenProcess,
    PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
    PROCESS_POWER_THROTTLING_STATE, PROCESS_QUERY_LIMITED_INFORMATION, ProcessPowerThrottling,
};
use windows::core::NTSTATUS;

const SYSTEM_PROCESS_INFORMATION_CLASS: u32 = 5;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const THREAD_STATE_WAITING: u32 = 5;
const KWAIT_REASON_SUSPENDED: u32 = 5;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(
        system_information_class: u32,
        system_information: *mut c_void,
        system_information_length: u32,
        return_length: *mut u32,
    ) -> NTSTATUS;
}

#[repr(C)]
#[derive(Clone, Copy)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *mut u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SystemThreadInformation {
    kernel_time: i64,
    user_time: i64,
    create_time: i64,
    wait_time: u32,
    start_address: *mut c_void,
    client_id: [usize; 2],
    priority: i32,
    base_priority: i32,
    context_switches: u32,
    thread_state: u32,
    wait_reason: u32,
    _reserved: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct SystemProcessInformation {
    next_entry_offset: u32,
    number_of_threads: u32,
    working_set_private_size: i64,
    hard_fault_count: u32,
    number_of_threads_high_watermark: u32,
    cycle_time: u64,
    create_time: i64,
    user_time: i64,
    kernel_time: i64,
    image_name: UnicodeString,
    base_priority: i32,
    unique_process_id: usize,
    inherited_from_unique_process_id: usize,
    handle_count: u32,
    session_id: u32,
    unique_process_key: usize,
    peak_virtual_size: usize,
    virtual_size: usize,
    page_fault_count: u32,
    peak_working_set_size: usize,
    working_set_size: usize,
    quota_peak_paged_pool_usage: usize,
    quota_paged_pool_usage: usize,
    quota_peak_non_paged_pool_usage: usize,
    quota_non_paged_pool_usage: usize,
    pagefile_usage: usize,
    peak_pagefile_usage: usize,
    private_page_count: usize,
    read_operation_count: i64,
    write_operation_count: i64,
    other_operation_count: i64,
    read_transfer_count: i64,
    write_transfer_count: i64,
    other_transfer_count: i64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProcessStatus {
    #[default]
    Running,
    Efficiency,
    Suspended,
}

impl ProcessStatus {
    pub const fn icon(self) -> Option<&'static str> {
        match self {
            Self::Running => None,
            Self::Efficiency => Some("icons/energy_savings.svg"),
            Self::Suspended => Some("icons/snowflake.svg"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) struct ProcKey {
    pub pid: u32,
    pub create_time: i64,
}

#[derive(Clone)]
pub(super) struct RawProcess {
    pub key: ProcKey,
    pub ppid: u32,
    pub name: String,
    pub status: ProcessStatus,
    pub cpu_time_100ns: u64,
    pub private_working_set_bytes: u64,
    pub io_transfer_bytes: u64,
}

pub(super) struct ProcessWalker {
    sys_buf: Vec<u64>,
}

impl ProcessWalker {
    pub(super) fn new() -> Self {
        Self { sys_buf: vec![0u64; 64 * 1024] }
    }

    pub(super) fn snapshot(&mut self, want_status: bool, out: &mut Vec<RawProcess>) -> bool {
        out.clear();
        if !self.query_system_processes() {
            return false;
        }

        let base_ptr = self.sys_buf.as_ptr() as *const u8;
        let mut offset = 0usize;

        loop {
            let spi = unsafe { &*(base_ptr.add(offset) as *const SystemProcessInformation) };
            let pid = spi.unique_process_id as u32;
            let ppid = spi.inherited_from_unique_process_id as u32;
            let name = if pid == 0 {
                "System Idle Process".to_owned()
            } else {
                unicode_string_to_string(spi.image_name)
            };

            let status = if want_status && pid > 4 {
                if spi.number_of_threads > 0
                    && threads_all_suspended(base_ptr, offset, spi.number_of_threads as usize)
                {
                    ProcessStatus::Suspended
                } else if check_pid_efficiency(pid) {
                    ProcessStatus::Efficiency
                } else {
                    ProcessStatus::Running
                }
            } else {
                ProcessStatus::Running
            };

            let cpu_time_100ns =
                (spi.kernel_time.max(0) as u64).saturating_add(spi.user_time.max(0) as u64);
            let io_transfer_bytes = (spi.read_transfer_count.max(0) as u64)
                .saturating_add(spi.write_transfer_count.max(0) as u64);

            out.push(RawProcess {
                key: ProcKey { pid, create_time: spi.create_time },
                ppid,
                name,
                status,
                cpu_time_100ns,
                private_working_set_bytes: spi.working_set_private_size.max(0) as u64,
                io_transfer_bytes,
            });

            if spi.next_entry_offset == 0 {
                break;
            }
            offset += spi.next_entry_offset as usize;
        }

        true
    }

    fn query_system_processes(&mut self) -> bool {
        loop {
            let mut needed = 0u32;
            let byte_len = (self.sys_buf.len() * size_of::<u64>()) as u32;
            let status = unsafe {
                NtQuerySystemInformation(
                    SYSTEM_PROCESS_INFORMATION_CLASS,
                    self.sys_buf.as_mut_ptr().cast(),
                    byte_len,
                    &mut needed,
                )
            };
            if status.is_ok() {
                return true;
            }
            if status.0 == STATUS_INFO_LENGTH_MISMATCH {
                let target_bytes = (needed as usize).max(byte_len as usize * 2) + 64 * 1024;
                let target_words = target_bytes.div_ceil(size_of::<u64>());
                self.sys_buf.resize(target_words, 0);
                continue;
            }
            return false;
        }
    }
}

#[inline]
fn threads_all_suspended(base_ptr: *const u8, proc_offset: usize, count: usize) -> bool {
    let threads_ptr = unsafe {
        base_ptr.add(proc_offset + size_of::<SystemProcessInformation>())
            as *const SystemThreadInformation
    };
    let threads = unsafe { std::slice::from_raw_parts(threads_ptr, count) };
    threads
        .iter()
        .all(|t| t.thread_state == THREAD_STATE_WAITING && t.wait_reason == KWAIT_REASON_SUSPENDED)
}

fn check_pid_efficiency(pid: u32) -> bool {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let eff = is_efficiency_mode(handle);
    unsafe {
        let _ = CloseHandle(handle);
    }
    eff
}

pub fn is_efficiency_mode(handle: HANDLE) -> bool {
    let mut state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: 0,
        StateMask: 0,
    };

    let eco_qos = unsafe {
        GetProcessInformation(
            handle,
            ProcessPowerThrottling,
            (&mut state as *mut PROCESS_POWER_THROTTLING_STATE).cast(),
            size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    }
    .is_ok()
        && (state.ControlMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED) != 0
        && (state.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED) != 0;

    let idle_prio = unsafe { GetPriorityClass(handle) } == IDLE_PRIORITY_CLASS.0;

    eco_qos && idle_prio
}

fn unicode_string_to_string(us: UnicodeString) -> String {
    let chars = (us.length as usize) / 2;
    if us.buffer.is_null() || chars == 0 {
        return String::new();
    }
    let slice = unsafe { std::slice::from_raw_parts(us.buffer, chars) };
    OsString::from_wide(slice).to_string_lossy().into_owned()
}

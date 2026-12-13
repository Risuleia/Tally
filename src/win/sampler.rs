use std::{
    collections::HashMap,
    ffi::{OsString, c_void},
    os::windows::ffi::{OsStrExt, OsStringExt},
    time::Instant,
};

use windows::{
    Win32::{
        Foundation::{CloseHandle, FILETIME, HANDLE},
        System::Threading::{
            GetPriorityClass, GetProcessInformation, GetSystemTimes, IDLE_PRIORITY_CLASS,
            OpenProcess, PROCESS_NAME_WIN32, PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            PROCESS_POWER_THROTTLING_EXECUTION_SPEED, PROCESS_POWER_THROTTLING_STATE,
            PROCESS_QUERY_LIMITED_INFORMATION, ProcessPowerThrottling, QueryFullProcessImageNameW,
        },
    },
    core::{NTSTATUS, PWSTR},
};

const SYSTEM_PROCESS_INFORMATION_CLASS: u32 = 5;
const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004_u32 as i32;
const THREAD_STATE_WAITING: u32 = 5;
const KWAIT_REASON_SUSPENDED: u32 = 5;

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

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQuerySystemInformation(
        system_information_class: u32,
        system_information: *mut c_void,
        system_information_length: u32,
        return_length: *mut u32,
    ) -> NTSTATUS;

    fn NtQueryInformationProcess(
        process_handle: HANDLE,
        process_information_class: u32,
        process_information: *mut c_void,
        process_information_length: u32,
        return_length: *mut u32,
    ) -> NTSTATUS;
}

#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(lptstr_filename: *const u16, lpdw_handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(
        lptstr_filename: *const u16,
        dw_handle: u32,
        dw_len: u32,
        lp_data: *mut c_void,
    ) -> i32;
    fn VerQueryValueW(
        p_block: *const c_void,
        lp_sub_block: *const u16,
        lplp_buffer: *mut *mut c_void,
        pu_len: *mut u32,
    ) -> i32;
}

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ColumnId {
    Status = 0,
    Publisher = 1,
    Pid = 2,
    ProcessName = 3,
    CommandLine = 4,
    Cpu = 5,
    Memory = 6,
    Disk = 7,
    Network = 8,
    Gpu = 9,
    GpuEngine = 10,
    PowerUsage = 11,
    PowerTrend = 12,
}

impl ColumnId {
    pub const COUNT: usize = 13;

    pub const ALL: [Self; Self::COUNT] = [
        Self::ProcessName,
        Self::Status,
        Self::Publisher,
        Self::Pid,
        Self::CommandLine,
        Self::Cpu,
        Self::Memory,
        Self::Disk,
        Self::Network,
        Self::Gpu,
        Self::GpuEngine,
        Self::PowerUsage,
        Self::PowerTrend,
    ];

    #[inline]
    pub const fn bit(self) -> u16 {
        1u16 << (self as u8)
    }

    pub const DEFAULT_MASK: u16 = Self::ProcessName.bit()
        | Self::Status.bit()
        | Self::Cpu.bit()
        | Self::Memory.bit()
        | Self::Disk.bit();

    #[inline]
    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn header_label(self) -> &'static str {
        match self {
            Self::ProcessName => "Process",
            Self::Pid => "PID",
            Self::Status => "Status",
            Self::Publisher => "Publisher",
            Self::CommandLine => "Command line",
            Self::Cpu => "CPU",
            Self::Memory => "Memory",
            Self::Disk => "Disk",
            Self::Network => "Network",
            Self::Gpu => "GPU",
            Self::GpuEngine => "GPU engine",
            Self::PowerUsage => "Power usage",
            Self::PowerTrend => "Power trend",
        }
    }

    pub const fn default_width(self) -> f32 {
        match self {
            Self::ProcessName => 360.0,
            Self::Pid => 72.0,
            Self::Status => 116.0,
            Self::Publisher => 160.0,
            Self::CommandLine => 240.0,
            Self::Cpu => 96.0,
            Self::Memory => 96.0,
            Self::Disk => 96.0,
            Self::Network => 96.0,
            Self::Gpu => 96.0,
            Self::GpuEngine => 128.0,
            Self::PowerUsage => 108.0,
            Self::PowerTrend => 108.0,
        }
    }

    pub fn default_widths() -> [f32; Self::COUNT] {
        let mut widths = [0.0; Self::COUNT];
        for col in Self::ALL {
            widths[col.index()] = col.default_width();
        }
        widths
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcessStatus {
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

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum PowerLevel {
    VeryLow,
    Low,
    Moderate,
    High,
    VeryHigh,
}

impl PowerLevel {
    pub const fn label(self) -> &'static str {
        match self {
            Self::VeryLow => "Very low",
            Self::Low => "Low",
            Self::Moderate => "Moderate",
            Self::High => "High",
            Self::VeryHigh => "Very high",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ProcessSample {
    pub pid: u32,
    pub ppid: u32,
    pub start_time: u64,
    pub name: String,
    pub status: ProcessStatus,
    pub publisher: Option<String>,
    pub exe_path: Option<String>,
    pub command_line: Option<String>,
    pub cpu_pct: f32,
    pub private_bytes: u64,
    pub disk_bps: u64,
    pub net_bps: u64,
    pub gpu_pct: f32,
    pub gpu_engine: Option<String>,
    pub power_usage: PowerLevel,
    pub power_trend: PowerLevel,
}

#[derive(Clone, Copy)]
struct PrevCounters {
    pid: u32,
    create_time: i64,
    proc_time_100ns: u64,
    io_bytes: u64,
    power_ema: f32,
}

#[derive(Default)]
struct StaticPidInfo {
    create_time: i64,
    exe_path: Option<String>,
    exe_resolved: bool,
    command_line: Option<String>,
    cmd_resolved: bool,
    publisher: Option<String>,
    pub_resolved: bool,
}

pub struct Sampler {
    prev: Vec<PrevCounters>,
    next: Vec<PrevCounters>,
    static_cache: HashMap<u32, StaticPidInfo>,
    prev_sys_total: u64,
    prev_tick: Instant,
    sys_buf: Vec<u64>,
    path_buf: Vec<u16>,
    cmd_buf: Vec<u64>,
}

impl Sampler {
    pub fn new() -> Self {
        Self {
            prev: Vec::with_capacity(256),
            next: Vec::with_capacity(256),
            static_cache: HashMap::with_capacity(256),
            prev_sys_total: read_system_total_100ns(),
            prev_tick: Instant::now(),
            sys_buf: vec![0u64; 64 * 1024],
            path_buf: vec![0u16; 1024],
            cmd_buf: vec![0u64; 1024],
        }
    }

    pub fn sample_into(&mut self, col_mask: u16, out: &mut Vec<ProcessSample>) {
        out.clear();
        self.next.clear();

        let now = Instant::now();
        let dt_secs = now.duration_since(self.prev_tick).as_secs_f64().max(0.001);
        self.prev_tick = now;

        let sys_total = read_system_total_100ns();
        let sys_delta = sys_total.saturating_sub(self.prev_sys_total).max(1) as f64;
        self.prev_sys_total = sys_total;

        let want_status = (col_mask & ColumnId::Status.bit()) != 0;
        let want_publisher = (col_mask & ColumnId::Publisher.bit()) != 0;
        let want_cmdline = (col_mask & ColumnId::CommandLine.bit()) != 0;
        let want_mem = (col_mask & ColumnId::Memory.bit()) != 0;
        let want_disk = (col_mask & ColumnId::Disk.bit()) != 0;
        let want_net = (col_mask & ColumnId::Network.bit()) != 0;
        let want_gpu = (col_mask & ColumnId::Gpu.bit()) != 0;
        let want_gpu_engine = (col_mask & ColumnId::GpuEngine.bit()) != 0;
        let want_power =
            (col_mask & (ColumnId::PowerUsage.bit() | ColumnId::PowerTrend.bit())) != 0;

        if !self.query_system_processes() {
            return;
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

            let proc_time =
                (spi.kernel_time.max(0) as u64).saturating_add(spi.user_time.max(0) as u64);
            let io_bytes = (spi.read_transfer_count.max(0) as u64)
                .saturating_add(spi.write_transfer_count.max(0) as u64);
            let private_bytes = if want_mem { spi.private_page_count as u64 } else { 0 };

            let suspended = want_status
                && pid > 4
                && spi.number_of_threads > 0
                && threads_all_suspended(base_ptr, offset, spi.number_of_threads as usize);

            let mut status =
                if suspended { ProcessStatus::Suspended } else { ProcessStatus::Running };
            let mut command_line = None;
            let mut publisher = None;

            let info = self.static_cache.entry(pid).or_default();
            if info.create_time != spi.create_time {
                *info = StaticPidInfo { create_time: spi.create_time, ..Default::default() };
            }

            let need_efficiency = want_status && !suspended && pid > 4;
            let need_exe = !info.exe_resolved && pid > 4;
            let need_cmd = want_cmdline && !info.cmd_resolved && pid > 4;

            if need_efficiency || need_exe || need_cmd {
                if let Ok(handle) =
                    unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
                {
                    if need_efficiency && is_efficiency_mode(handle) {
                        status = ProcessStatus::Efficiency;
                    }
                    if need_exe {
                        info.exe_path = read_image_path(handle, &mut self.path_buf);
                        info.exe_resolved = true;
                    }
                    if need_cmd {
                        info.command_line = read_command_line(handle, &mut self.cmd_buf);
                        info.cmd_resolved = true;
                    }
                    unsafe {
                        let _ = CloseHandle(handle);
                    }
                } else {
                    if need_exe {
                        info.exe_resolved = true;
                    }
                    if need_cmd {
                        info.cmd_resolved = true;
                    }
                }
            }

            if want_publisher && !info.pub_resolved {
                info.publisher = info.exe_path.as_deref().and_then(read_file_company_name);
                info.pub_resolved = true;
            }

            let exe_path = info.exe_path.clone();
            if want_cmdline {
                command_line = info.command_line.clone();
            }
            if want_publisher {
                publisher = info.publisher.clone();
            }

            let (cpu_pct, disk_bps, prev_ema) =
                match self.prev.binary_search_by_key(&pid, |p| p.pid) {
                    Ok(idx) if self.prev[idx].create_time == spi.create_time => {
                        let prev = self.prev[idx];
                        let cpu_d = proc_time.saturating_sub(prev.proc_time_100ns) as f64;
                        let io_d = io_bytes.saturating_sub(prev.io_bytes) as f64;
                        (
                            ((cpu_d / sys_delta) * 100.0).clamp(0.0, 100.0) as f32,
                            (io_d / dt_secs) as u64,
                            prev.power_ema,
                        )
                    }
                    _ => (0.0, 0, 0.0),
                };

            let net_bps = if want_net { 0 } else { 0 };
            let gpu_pct = if want_gpu { 0.0 } else { 0.0 };
            let gpu_engine = if want_gpu_engine { None } else { None };

            let power_score = if want_power {
                cpu_pct + (disk_bps as f32 / (10.0 * 1024.0 * 1024.0)) + (gpu_pct * 0.5)
            } else {
                0.0
            };
            let power_ema = prev_ema * 0.8 + power_score * 0.2;

            self.next.push(PrevCounters {
                pid,
                create_time: spi.create_time,
                proc_time_100ns: proc_time,
                io_bytes,
                power_ema,
            });

            out.push(ProcessSample {
                pid,
                ppid,
                start_time: spi.create_time as u64,
                name,
                status,
                publisher,
                exe_path,
                command_line,
                cpu_pct,
                private_bytes,
                disk_bps: if want_disk { disk_bps } else { 0 },
                net_bps,
                gpu_pct,
                gpu_engine,
                power_usage: classify_power(power_score),
                power_trend: classify_power(power_ema),
            });

            if spi.next_entry_offset == 0 {
                break;
            }
            offset += spi.next_entry_offset as usize;
        }

        self.next.sort_unstable_by_key(|c| c.pid);
        let next = &self.next;
        self.static_cache.retain(|pid, _| next.binary_search_by_key(pid, |c| c.pid).is_ok());
        std::mem::swap(&mut self.prev, &mut self.next);
    }

    fn query_system_processes(&mut self) -> bool {
        loop {
            let mut needed = 0u32;
            let byte_len = (self.sys_buf.len() * std::mem::size_of::<u64>()) as u32;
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
                let target_words = target_bytes.div_ceil(std::mem::size_of::<u64>());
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
        base_ptr.add(proc_offset + std::mem::size_of::<SystemProcessInformation>())
            as *const SystemThreadInformation
    };
    let threads = unsafe { std::slice::from_raw_parts(threads_ptr, count) };
    threads
        .iter()
        .all(|t| t.thread_state == THREAD_STATE_WAITING && t.wait_reason == KWAIT_REASON_SUSPENDED)
}

#[inline]
fn classify_power(score: f32) -> PowerLevel {
    if score >= 25.0 {
        PowerLevel::VeryHigh
    } else if score >= 10.0 {
        PowerLevel::High
    } else if score >= 3.0 {
        PowerLevel::Moderate
    } else if score >= 0.5 {
        PowerLevel::Low
    } else {
        PowerLevel::VeryLow
    }
}

#[inline]
fn filetime_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_system_total_100ns() -> u64 {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();

    if unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) }.is_ok() {
        filetime_u64(kernel).saturating_add(filetime_u64(user))
    } else {
        1
    }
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
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    }
    .is_ok()
        && (state.ControlMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED) != 0
        && (state.StateMask & PROCESS_POWER_THROTTLING_EXECUTION_SPEED) != 0;

    let idle_prio = unsafe { GetPriorityClass(handle) } == IDLE_PRIORITY_CLASS.0;

    eco_qos && idle_prio
}

fn read_image_path(handle: HANDLE, buf: &mut [u16]) -> Option<String> {
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    }
    .is_ok();

    if ok && len > 0 {
        Some(OsString::from_wide(&buf[..len as usize]).to_string_lossy().into_owned())
    } else {
        None
    }
}

fn read_command_line(handle: HANDLE, buf: &mut Vec<u64>) -> Option<String> {
    let mut needed = 0u32;
    let byte_len = (buf.len() * std::mem::size_of::<u64>()) as u32;
    let status = unsafe {
        NtQueryInformationProcess(
            handle,
            PROCESS_COMMAND_LINE_INFORMATION,
            buf.as_mut_ptr().cast(),
            byte_len,
            &mut needed,
        )
    };
    if status.is_err() && needed as usize > byte_len as usize && needed <= 65_536 {
        buf.resize((needed as usize).div_ceil(std::mem::size_of::<u64>()), 0);
        let retry_len = (buf.len() * std::mem::size_of::<u64>()) as u32;
        let retry = unsafe {
            NtQueryInformationProcess(
                handle,
                PROCESS_COMMAND_LINE_INFORMATION,
                buf.as_mut_ptr().cast(),
                retry_len,
                &mut needed,
            )
        };
        if retry.is_err() {
            return None;
        }
    } else if status.is_err() {
        return None;
    }

    let us = unsafe { *(buf.as_ptr() as *const UnicodeString) };
    let chars = (us.length as usize) / 2;
    if us.buffer.is_null() || chars == 0 {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(us.buffer, chars) };
    Some(OsString::from_wide(slice).to_string_lossy().into_owned())
}

fn read_file_company_name(path: &str) -> Option<String> {
    let wide: Vec<u16> = OsString::from(path).encode_wide().chain(Some(0)).collect();
    let mut dummy = 0u32;
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), &mut dummy) };
    if size == 0 {
        return None;
    }
    let mut block = vec![0u8; size as usize];
    if unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr().cast()) } == 0 {
        return None;
    }

    let trans_key: Vec<u16> =
        OsString::from(r"\VarFileInfo\Translation").encode_wide().chain(Some(0)).collect();
    let mut trans_ptr: *mut c_void = std::ptr::null_mut();
    let mut trans_len = 0u32;
    let (lang, codepage) = if unsafe {
        VerQueryValueW(block.as_ptr().cast(), trans_key.as_ptr(), &mut trans_ptr, &mut trans_len)
    } != 0
        && trans_len >= 4
        && !trans_ptr.is_null()
    {
        let pair = unsafe { std::slice::from_raw_parts(trans_ptr as *const u16, 2) };
        (pair[0], pair[1])
    } else {
        (0x0409, 0x04B0)
    };

    let sub = format!(r"\StringFileInfo\{lang:04x}{codepage:04x}\CompanyName");
    let sub_w: Vec<u16> = OsString::from(sub).encode_wide().chain(Some(0)).collect();
    let mut val_ptr: *mut c_void = std::ptr::null_mut();
    let mut val_len = 0u32;
    if unsafe { VerQueryValueW(block.as_ptr().cast(), sub_w.as_ptr(), &mut val_ptr, &mut val_len) }
        == 0
        || val_ptr.is_null()
        || val_len == 0
    {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize) };
    let text = utf16_z_to_string(slice).trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

fn unicode_string_to_string(us: UnicodeString) -> String {
    let chars = (us.length as usize) / 2;
    if us.buffer.is_null() || chars == 0 {
        return String::new();
    }
    let slice = unsafe { std::slice::from_raw_parts(us.buffer, chars) };
    OsString::from_wide(slice).to_string_lossy().into_owned()
}

fn utf16_z_to_string(slice: &[u16]) -> String {
    let end = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    OsString::from_wide(&slice[..end]).to_string_lossy().into_owned()
}

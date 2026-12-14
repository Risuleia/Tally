use std::{
    collections::HashMap,
    ffi::{OsStr, c_void},
    os::windows::ffi::OsStrExt,
};

const ERROR_SUCCESS: u32 = 0;
const PDH_MORE_DATA: u32 = 0x8000_07D2;
const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_CSTATUS_VALID_DATA: u32 = 0x0000_0000;
const PDH_CSTATUS_NEW_DATA: u32 = 0x0000_0001;

#[link(name = "pdh")]
unsafe extern "system" {
    fn PdhOpenQueryW(data_source: *const u16, user_data: usize, query: *mut isize) -> u32;
    fn PdhAddEnglishCounterW(
        query: isize,
        full_counter_path: *const u16,
        user_data: usize,
        counter: *mut isize,
    ) -> u32;
    fn PdhCollectQueryData(query: isize) -> u32;
    fn PdhGetFormattedCounterArrayW(
        counter: isize,
        format: u32,
        buffer_size: *mut u32,
        item_count: *mut u32,
        item_buffer: *mut c_void,
    ) -> u32;
    fn PdhCloseQuery(query: isize) -> u32;
}

#[repr(C)]
#[derive(Clone, Copy)]
union PdhFmtValueUnion {
    long_value: i32,
    double_value: f64,
    large_value: i64,
    ansi_string_value: *const u8,
    wide_string_value: *const u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValue {
    c_status: u32,
    value: PdhFmtValueUnion,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct PdhFmtCounterValueItemW {
    name: *const u16,
    fmt_value: PdhFmtCounterValue,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct EngineKey {
    pid: u32,
    luid_hi: u32,
    luid_lo: u32,
    phys: u32,
}

#[derive(Clone, Debug, Default)]
pub(super) struct GpuSample {
    pub pct: f32,
    pub engine: Option<String>,
}

pub(super) struct GpuTracker {
    query: isize,
    counter: isize,
    primed: bool,
    buf: Vec<u8>,
}

impl GpuTracker {
    pub(super) fn new() -> Option<Self> {
        let mut query: isize = 0;
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut query) } != ERROR_SUCCESS {
            return None;
        }

        let path: Vec<u16> = OsStr::new(r"\GPU Engine(*)\Utilization Percentage")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
        let mut counter: isize = 0;
        if unsafe { PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) } != ERROR_SUCCESS
        {
            unsafe { PdhCloseQuery(query) };
            return None;
        }

        Some(Self { query, counter, primed: false, buf: vec![0u8; 64 * 1024] })
    }

    pub(super) fn sample(&mut self, out: &mut HashMap<u32, GpuSample>) {
        out.clear();
        if unsafe { PdhCollectQueryData(self.query) } != ERROR_SUCCESS {
            return;
        }
        if !self.primed {
            self.primed = true;
            return;
        }

        let mut buf_size = self.buf.len() as u32;
        let mut item_count = 0u32;
        let mut status = unsafe {
            PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                self.buf.as_mut_ptr().cast(),
            )
        };

        if status == PDH_MORE_DATA {
            self.buf.resize((buf_size as usize).max(self.buf.len() * 2), 0);
            buf_size = self.buf.len() as u32;
            status = unsafe {
                PdhGetFormattedCounterArrayW(
                    self.counter,
                    PDH_FMT_DOUBLE,
                    &mut buf_size,
                    &mut item_count,
                    self.buf.as_mut_ptr().cast(),
                )
            };
        }

        if status != ERROR_SUCCESS || item_count == 0 {
            return;
        }

        let items = unsafe {
            std::slice::from_raw_parts(
                self.buf.as_ptr().cast::<PdhFmtCounterValueItemW>(),
                item_count as usize,
            )
        };

        let mut by_engine: HashMap<(EngineKey, String), f64> = HashMap::new();
        for item in items {
            let cs = item.fmt_value.c_status;
            if (cs != PDH_CSTATUS_VALID_DATA && cs != PDH_CSTATUS_NEW_DATA) || item.name.is_null() {
                continue;
            }
            let val = unsafe { item.fmt_value.value.double_value };
            if !val.is_finite() || val < 0.0 {
                continue;
            }

            let inst = unsafe { read_wide_cstr(item.name) };
            let Some((key, engtype)) = parse_instance(&inst) else {
                continue;
            };
            *by_engine.entry((key, engtype)).or_insert(0.0) += val;
        }

        for ((key, engtype), sum) in by_engine {
            let pct = (sum.clamp(0.0, 100.0)) as f32;
            let entry = out.entry(key.pid).or_default();
            let label = || format!("GPU {} - {engtype}", key.phys);
            if pct > entry.pct {
                entry.pct = pct;
                entry.engine = Some(label());
            } else if entry.pct == 0.0 && (entry.engine.is_none() || engtype == "3D") {
                entry.engine = Some(label());
            }
        }
    }
}

impl Drop for GpuTracker {
    fn drop(&mut self) {
        if self.query != 0 {
            unsafe { PdhCloseQuery(self.query) };
        }
    }
}

unsafe fn read_wide_cstr(ptr: *const u16) -> String {
    let mut len = 0usize;
    while unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    let slice = unsafe { std::slice::from_raw_parts(ptr, len) };
    String::from_utf16_lossy(slice)
}

// Format: pid_1388_luid_0x00000000_0x00011372_phys_0_eng_8_engtype_Compute_1
fn parse_instance(inst: &str) -> Option<(EngineKey, String)> {
    let pid_rest = inst.strip_prefix("pid_")?;
    let (pid_str, rest) = pid_rest.split_once("_luid_")?;
    let pid = pid_str.parse::<u32>().ok()?;

    let (hi_str, rest) = rest.split_once('_')?;
    let (lo_str, rest) = rest.split_once("_phys_")?;
    let luid_hi = u32::from_str_radix(hi_str.strip_prefix("0x").unwrap_or(hi_str), 16).ok()?;
    let luid_lo = u32::from_str_radix(lo_str.strip_prefix("0x").unwrap_or(lo_str), 16).ok()?;

    let (phys_str, rest) = rest.split_once("_eng_")?;
    let phys = phys_str.parse::<u32>().ok()?;
    let (_, engtype) = rest.split_once("_engtype_")?;
    if engtype.is_empty() {
        return None;
    }

    Some((EngineKey { pid, luid_hi, luid_lo, phys }, engtype.to_owned()))
}

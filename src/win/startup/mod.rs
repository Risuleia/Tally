use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::Path,
};

use windows::{
    Win32::{
        Foundation::FILETIME,
        System::{
            Environment::ExpandEnvironmentStringsW,
            EventLog::{
                EVT_HANDLE, EvtClose, EvtNext, EvtQuery, EvtQueryChannelPath,
                EvtQueryReverseDirection, EvtRender, EvtRenderEventXml,
            },
            Registry::{
                HKEY, KEY_READ, KEY_WOW64_32KEY, KEY_WOW64_64KEY, REG_BINARY, RegCloseKey,
                RegEnumValueW, RegOpenKeyExW,
            },
            Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime},
        },
    },
    core::{PCWSTR, PWSTR},
};

use crate::{
    util::to_wide,
    win::actions::startup::{StartupSource, StartupStatus},
};

mod folders;
mod packaged;
mod registry;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum StartupImpact {
    None,
    NotMeasured,
    Low,
    Medium,
    High,
}

impl StartupImpact {
    pub const fn label(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::NotMeasured => "Not measured",
            Self::Low => "Low",
            Self::Medium => "Medium",
            Self::High => "High",
        }
    }
}

#[derive(Debug, Clone)]
pub struct StartupEntry {
    pub id: u64,
    pub name: String,
    pub exe_name: String,
    pub target_path: String,
    pub command_line: String,
    pub source: StartupSource,
    pub startup_type: &'static str,
    pub status: StartupStatus,
    pub impact: StartupImpact,
    pub disk_io_bytes: Option<u64>,
    pub cpu_ms: Option<u64>,
    pub disabled_filetime: Option<u64>,
    pub disabled_time_label: String,
    pub package_aumid: Option<String>,
}

struct PerfMetric {
    cpu_ms: u64,
    disk_io_bytes: u64,
}

pub fn collect_startup_entries() -> Vec<StartupEntry> {
    let mut entries = Vec::new();
    let mut seen = HashSet::new();
    let perf_map = read_startup_perf_metrics();

    registry::collect_registry_runs(&mut entries, &mut seen, &perf_map);
    folders::collect_startup_folders(&mut entries, &mut seen, &perf_map);
    packaged::collect_packaged_tasks(&mut entries, &mut seen, &perf_map);

    entries.sort_by(|a, b| {
        a.name
            .to_ascii_lowercase()
            .cmp(&b.name.to_ascii_lowercase())
            .then_with(|| a.startup_type.cmp(b.startup_type))
    });
    entries
}

fn resolve_telemetry(
    status: StartupStatus,
    target_path: &str,
    exe_name: &str,
    perf_map: &HashMap<String, PerfMetric>,
) -> (StartupImpact, u64, u64) {
    if status == StartupStatus::Disabled {
        return (StartupImpact::None, 0, 0);
    }

    let key_path = target_path.trim().trim_matches('"').to_ascii_lowercase();
    let key_exe = exe_name.trim().to_ascii_lowercase();
    let hit = (!key_path.is_empty())
        .then(|| perf_map.get(&key_path))
        .flatten()
        .or_else(|| (!key_exe.is_empty()).then(|| perf_map.get(&key_exe)).flatten());

    match hit {
        Some(m) => {
            let impact = if m.cpu_ms >= 1000 || m.disk_io_bytes >= 10 * 1024 * 1024 {
                StartupImpact::High
            } else if m.cpu_ms >= 300 || m.disk_io_bytes >= 2 * 1024 * 1024 {
                StartupImpact::Medium
            } else {
                StartupImpact::Low
            };
            (impact, m.disk_io_bytes, m.cpu_ms)
        }
        None => (StartupImpact::NotMeasured, 0, 0),
    }
}

fn read_startup_perf_metrics() -> HashMap<String, PerfMetric> {
    let mut map = HashMap::new();
    let channel = to_wide("Microsoft-Windows-Diagnostics-Performance/Operational");
    let query = to_wide("*[System[(EventID >= 101 and EventID <= 109)]]");

    let handle = unsafe {
        EvtQuery(
            None,
            PCWSTR(channel.as_ptr()),
            PCWSTR(query.as_ptr()),
            EvtQueryChannelPath.0 | EvtQueryReverseDirection.0,
        )
    };
    let Ok(query_handle) = handle else {
        return map;
    };

    let mut events = [0isize; 32];
    let mut returned = 0u32;
    let ok = unsafe { EvtNext(query_handle, &mut events, 500, 0, &mut returned) }.is_ok();

    if ok {
        for &raw_ev in &events[..returned as usize] {
            let ev = EVT_HANDLE(raw_ev);
            if let Some(xml) = render_event_xml(ev) {
                if let Some((path, name, cpu_ms, disk_bytes)) = parse_perf_event_xml(&xml) {
                    if !path.is_empty() {
                        map.entry(path).or_insert(PerfMetric { cpu_ms, disk_io_bytes: disk_bytes });
                    }
                    if !name.is_empty() {
                        map.entry(name).or_insert(PerfMetric { cpu_ms, disk_io_bytes: disk_bytes });
                    }
                }
            }
            unsafe {
                let _ = EvtClose(ev);
            }
        }
    }

    unsafe {
        let _ = EvtClose(query_handle);
    }
    map
}

fn render_event_xml(event: EVT_HANDLE) -> Option<String> {
    let mut buf_used = 0u32;
    let mut prop_count = 0u32;
    let _ = unsafe {
        EvtRender(None, event, EvtRenderEventXml.0, 0, None, &mut buf_used, &mut prop_count)
    };
    if buf_used == 0 {
        return None;
    }

    let mut buf = vec![0u16; (buf_used as usize).div_ceil(2)];
    unsafe {
        EvtRender(
            None,
            event,
            EvtRenderEventXml.0,
            buf_used,
            Some(buf.as_mut_ptr().cast()),
            &mut buf_used,
            &mut prop_count,
        )
        .ok()?;
    }
    Some(wide_cstr(&buf))
}

fn parse_perf_event_xml(xml: &str) -> Option<(String, String, u64, u64)> {
    let path = extract_event_data(xml, "Path").unwrap_or_default().to_ascii_lowercase();
    let name = extract_event_data(xml, "Name").unwrap_or_default().to_ascii_lowercase();
    let total_ms =
        extract_event_data(xml, "TotalTime").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);
    let disk_bytes =
        extract_event_data(xml, "DiskReadBytes").and_then(|s| s.parse::<u64>().ok()).unwrap_or(0);

    if path.is_empty() && name.is_empty() {
        return None;
    }
    Some((path, name, total_ms, disk_bytes))
}

fn extract_event_data<'a>(xml: &'a str, field: &str) -> Option<&'a str> {
    let needle_dq = format!("Name=\"{field}\"");
    let needle_sq = format!("Name='{field}'");
    let pos = xml.find(&needle_dq).or_else(|| xml.find(&needle_sq))?;
    let after = &xml[pos..];
    let gt = after.find('>')?;
    let content = &after[gt + 1..];
    let end = content.find("</Data>")?;
    Some(content[..end].trim())
}

fn entry_id(source: &StartupSource) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    match source {
        StartupSource::RegistryRun { hklm, wow64, value_name } => {
            0u8.hash(&mut h);
            hklm.hash(&mut h);
            wow64.hash(&mut h);
            value_name.to_ascii_lowercase().hash(&mut h);
        }
        StartupSource::StartupFolder { all_users, file_name } => {
            1u8.hash(&mut h);
            all_users.hash(&mut h);
            file_name.to_ascii_lowercase().hash(&mut h);
        }
        StartupSource::Packaged { package_family, task_id } => {
            2u8.hash(&mut h);
            package_family.to_ascii_lowercase().hash(&mut h);
            task_id.to_ascii_lowercase().hash(&mut h);
        }
    }
    h.finish()
}

fn open_key_read(root: HKEY, subkey: &str) -> Option<HKEY> {
    let subkey_w = to_wide(subkey);
    let mut hkey = HKEY::default();
    let access = KEY_READ | KEY_WOW64_64KEY;
    let res = unsafe { RegOpenKeyExW(root, PCWSTR(subkey_w.as_ptr()), Some(0), access, &mut hkey) };
    if res.is_ok() {
        return Some(hkey);
    }
    let res32 = unsafe {
        RegOpenKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            KEY_READ | KEY_WOW64_32KEY,
            &mut hkey,
        )
    };
    res32.is_ok().then_some(hkey)
}

fn read_startup_approved_map(
    root: HKEY,
    subkey: &str,
) -> HashMap<String, (StartupStatus, Option<u64>)> {
    let mut map = HashMap::new();
    let Some(hkey) = open_key_read(root, subkey) else {
        return map;
    };

    let mut idx = 0u32;
    let mut name_buf = vec![0u16; 512];
    let mut data_buf = vec![0u8; 64];

    loop {
        let mut name_len = name_buf.len() as u32;
        let mut data_len = data_buf.len() as u32;
        let mut val_type = 0u32;
        let status = unsafe {
            RegEnumValueW(
                hkey,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                Some(&mut val_type),
                Some(data_buf.as_mut_ptr()),
                Some(&mut data_len),
            )
        };
        if status.is_err() {
            break;
        }
        idx += 1;

        if val_type == REG_BINARY.0 && data_len >= 12 {
            let name =
                String::from_utf16_lossy(&name_buf[..name_len as usize]).to_ascii_lowercase();

            // Even byte 0 (0x02, 0x06) = Enabled; Odd byte 0 (0x03, 0x07) = Disabled
            let is_disabled = (data_buf[0] & 1) == 1;
            let lo = u32::from_le_bytes(data_buf[4..8].try_into().unwrap());
            let hi = u32::from_le_bytes(data_buf[8..12].try_into().unwrap());
            let ft = ((hi as u64) << 32) | (lo as u64);
            let disabled_ft = (is_disabled && ft != 0).then_some(ft);
            let st = if is_disabled { StartupStatus::Disabled } else { StartupStatus::Enabled };
            map.insert(name, (st, disabled_ft));
        }
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }
    map
}

fn file_name_or(path: &str, fallback: &str) -> String {
    Path::new(path)
        .file_name()
        .and_then(|s| s.to_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
        .to_owned()
}

fn expand_env(input: &str) -> String {
    if !input.contains('%') {
        return input.to_owned();
    }
    let src = to_wide(input);
    let needed = unsafe { ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), None) };
    if needed == 0 {
        return input.to_owned();
    }

    let mut dst = vec![0u16; needed as usize];
    let written = unsafe { ExpandEnvironmentStringsW(PCWSTR(src.as_ptr()), Some(&mut dst)) };
    if written == 0 { input.to_owned() } else { wide_cstr(&dst) }
}

fn format_filetime_local(ft_u64: u64) -> String {
    let ft = FILETIME { dwLowDateTime: ft_u64 as u32, dwHighDateTime: (ft_u64 >> 32) as u32 };
    let mut utc = Default::default();
    let mut local = Default::default();

    unsafe {
        if FileTimeToSystemTime(&ft, &mut utc).is_err() {
            return String::new();
        }
        if SystemTimeToTzSpecificLocalTime(None, &utc, &mut local).is_err() {
            local = utc;
        }
    }

    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        local.wYear, local.wMonth, local.wDay, local.wHour, local.wMinute
    )
}

fn wide_cstr(buf: &[u16]) -> String {
    let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    OsString::from_wide(&buf[..len]).to_string_lossy().into_owned()
}

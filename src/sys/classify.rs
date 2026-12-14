use std::{collections::HashMap, sync::Arc};

use gpui::RenderImage;
use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc;
use windows::{
    Win32::{
        Foundation::{CloseHandle, HWND, LPARAM},
        Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute},
        System::{
            Com::{COINIT_APARTMENTTHREADED, CoInitializeEx},
            RemoteDesktop::ProcessIdToSessionId,
            Threading::{
                OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
                QueryFullProcessImageNameW,
            },
        },
        UI::{
            Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
            WindowsAndMessaging::{
                EnumChildWindows, EnumWindows, GW_OWNER, GWL_EXSTYLE, GetClassNameW, GetWindow,
                GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
                IsWindowVisible, WS_EX_TOOLWINDOW,
            },
        },
    },
    core::{BOOL, GUID, PWSTR},
};

use crate::{
    ui::motion,
    win::sampler::{PowerHistory, PowerLevel, PowerTrend, PowerUsage, ProcessPort, ProcessStatus},
};

// PKEY_AppUserModel_ID: {9F4C2855-9F79-4B39-A8D0-E1D42DE1D5F3}, 5
const PKEY_APP_USER_MODEL_ID: PROPERTYKEY =
    PROPERTYKEY { fmtid: GUID::from_u128(0x9F4C2855_9F79_4B39_A8D0_E1D42DE1D5F3), pid: 5 };

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ProcessCategory {
    Apps,
    Background,
    Windows,
}

impl ProcessCategory {
    pub const ALL: [Self; 3] = [Self::Apps, Self::Background, Self::Windows];

    pub const fn heading(self) -> &'static str {
        match self {
            Self::Apps => "Apps",
            Self::Background => "Background Processes",
            Self::Windows => "Windows Processes",
        }
    }
}

#[derive(Default)]
pub struct WindowMeta {
    pub title: Option<String>,
    pub aumid: Option<String>,
}

fn is_application_frame_host(pid: u32) -> bool {
    let Ok(handle) = (unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }) else {
        return false;
    };
    let mut buf = [0u16; 260];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    }
    .is_ok();
    unsafe {
        let _ = CloseHandle(handle);
    }
    if !ok {
        return false;
    }
    let path = String::from_utf16_lossy(&buf[..len as usize]);
    path.rsplit(['\\', '/'])
        .next()
        .is_some_and(|exe| exe.eq_ignore_ascii_case("applicationframehost.exe"))
}

fn resolve_hosted_pid(frame_hwnd: HWND, outer_pid: u32) -> u32 {
    struct Probe {
        outer_pid: u32,
        core_pid: Option<u32>,
        any_other_pid: Option<u32>,
    }

    unsafe extern "system" fn child_visit(child: HWND, lparam: LPARAM) -> BOOL {
        let probe = unsafe { &mut *(lparam.0 as *mut Probe) };
        let mut child_pid = 0u32;
        unsafe { GetWindowThreadProcessId(child, Some(&mut child_pid)) };
        if child_pid != 0 && child_pid != probe.outer_pid {
            let mut cls = [0u16; 64];
            let n = unsafe { GetClassNameW(child, &mut cls) };
            let name = String::from_utf16_lossy(&cls[..n.max(0) as usize]);
            if name == "Windows.UI.Core.CoreWindow" {
                probe.core_pid = Some(child_pid);
                return BOOL(0);
            }
            if probe.any_other_pid.is_none() {
                probe.any_other_pid = Some(child_pid);
            }
        }
        BOOL(1)
    }

    let mut probe = Probe { outer_pid, core_pid: None, any_other_pid: None };
    unsafe {
        let _ = EnumChildWindows(
            Some(frame_hwnd),
            Some(child_visit),
            LPARAM((&mut probe as *mut Probe) as isize),
        );
    }
    probe.core_pid.or(probe.any_other_pid).unwrap_or(outer_pid)
}

fn read_window_aumid(hwnd: HWND) -> Option<String> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let store: IPropertyStore = SHGetPropertyStoreForWindow(hwnd).ok()?;
        let pv = store.GetValue(&PKEY_APP_USER_MODEL_ID).ok()?;
        let pw = PropVariantToStringAlloc(&pv).ok()?;
        let s = pw.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(pw.0.cast()));
        s.map(|v| v.trim().to_owned()).filter(|v| !v.is_empty())
    }
}

pub fn collect_app_windows() -> HashMap<u32, WindowMeta> {
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        if unsafe { !IsWindowVisible(hwnd).as_bool() } {
            return BOOL(1);
        }
        if unsafe { !GetWindow(hwnd, GW_OWNER).unwrap_or_default().is_invalid() } {
            return BOOL(1);
        }
        let ex_style = unsafe { GetWindowLongW(hwnd, GWL_EXSTYLE) } as u32;
        if (ex_style & WS_EX_TOOLWINDOW.0) != 0 {
            return BOOL(1);
        }
        let mut cloaked = 0u32;
        let _ = unsafe {
            DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                (&mut cloaked as *mut u32).cast(),
                std::mem::size_of::<u32>() as u32,
            )
        };
        if cloaked != 0 {
            return BOOL(1);
        }

        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return BOOL(1);
        }

        let mut pid = 0u32;
        unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
        if pid == 0 {
            return BOOL(1);
        }

        let is_frame = is_application_frame_host(pid);
        let target_pid = if is_frame { resolve_hosted_pid(hwnd, pid) } else { pid };
        let aumid = if is_frame { read_window_aumid(hwnd) } else { None };

        let map = unsafe { &mut *(lparam.0 as *mut HashMap<u32, WindowMeta>) };
        map.entry(target_pid).or_insert_with(|| {
            let mut buf = vec![0u16; (len as usize) + 1];
            let copied = unsafe { GetWindowTextW(hwnd, &mut buf) };
            let title = String::from_utf16_lossy(&buf[..copied as usize]).trim().to_owned();
            WindowMeta { title: (!title.is_empty()).then_some(title), aumid }
        });

        BOOL(1)
    }

    let mut map = HashMap::new();
    unsafe {
        let _ =
            EnumWindows(Some(visit), LPARAM((&mut map as *mut HashMap<u32, WindowMeta>) as isize));
    }
    map
}

pub fn classify_process(
    pid: u32,
    image_path: &str,
    publisher: Option<&str>,
    sys_root: &str,
    windows: &HashMap<u32, WindowMeta>,
) -> ProcessCategory {
    if windows.contains_key(&pid) {
        return ProcessCategory::Apps;
    }

    if pid <= 4 || image_path.is_empty() {
        return ProcessCategory::Windows;
    }

    let mut session_id = 1u32;
    let in_session_zero =
        unsafe { ProcessIdToSessionId(pid, &mut session_id).is_ok() } && session_id == 0;
    let in_windows = image_path.to_ascii_lowercase().starts_with(sys_root);
    let os_publisher =
        publisher.is_some_and(|p| p.to_ascii_lowercase().contains("microsoft windows"));

    if in_session_zero || in_windows || os_publisher {
        ProcessCategory::Windows
    } else {
        ProcessCategory::Background
    }
}

pub struct ProcessLeaf {
    pub pid: u32,
    pub label: String,
    pub exe_name: String,
    pub image_path: String,
    pub publisher: Option<String>,
    pub command_line: Option<String>,
    pub icon: Option<Arc<RenderImage>>,
    pub status: ProcessStatus,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub gpu_pct: f32,
    pub gpu_engine: Option<String>,
    pub disk_bps: u64,
    pub net_bps: u64,
    pub power_usage: PowerUsage,
    pub power_trend: PowerTrend,
    pub power_trend_score: f32,
    pub power_history: PowerHistory,
    pub ports: Vec<ProcessPort>,
}

pub struct ProcessGroup {
    pub group_key: u64,
    pub category: ProcessCategory,
    pub display_name: String,
    pub publisher: Option<String>,
    pub icon: Option<Arc<RenderImage>>,
    pub status: ProcessStatus,
    pub cpu_pct: f32,
    pub memory_bytes: u64,
    pub gpu_pct: f32,
    pub disk_bps: u64,
    pub net_bps: u64,
    pub power_usage: PowerUsage,
    pub power_trend: PowerTrend,
    pub power_trend_score: f32,
    pub power_history: PowerHistory,
    pub ports: Vec<ProcessPort>,
    pub children: Vec<ProcessLeaf>,
}

impl ProcessGroup {
    pub fn matches_query(&self, query: &str) -> bool {
        let q = query.trim().to_ascii_lowercase();
        if q.is_empty() {
            return true;
        }
        self.display_name.to_ascii_lowercase().contains(&q)
            || self.publisher.as_deref().is_some_and(|p| p.to_ascii_lowercase().contains(&q))
            || self.children.iter().any(|c| {
                c.pid.to_string().contains(&q)
                    || c.exe_name.to_ascii_lowercase().contains(&q)
                    || c.label.to_ascii_lowercase().contains(&q)
                    || c.ports.iter().any(|p| p.socket.local_port.to_string().contains(&q))
            })
    }
}

pub fn group_processes(items: Vec<(ProcessLeaf, String, ProcessCategory)>) -> Vec<ProcessGroup> {
    let mut by_key: HashMap<String, ProcessGroup> = HashMap::new();

    for (leaf, friendly_name, cat) in items {
        let raw_key = if !leaf.image_path.is_empty() {
            leaf.image_path.to_ascii_lowercase()
        } else {
            format!("pid:{}", leaf.pid)
        };

        let entry = by_key.entry(raw_key.clone()).or_insert_with(|| ProcessGroup {
            group_key: motion::key(&raw_key, 0),
            category: cat,
            display_name: friendly_name,
            publisher: leaf.publisher.clone(),
            icon: leaf.icon.clone(),
            status: ProcessStatus::Running,
            cpu_pct: 0.0,
            memory_bytes: 0,
            gpu_pct: 0.0,
            disk_bps: 0,
            net_bps: 0,
            power_usage: PowerLevel::VeryLow,
            power_trend: PowerLevel::VeryLow,
            power_trend_score: 0.0,
            power_history: PowerHistory::default(),
            ports: Vec::new(),
            children: Vec::new(),
        });

        if cat < entry.category {
            entry.category = cat;
        }
        if entry.publisher.is_none() {
            entry.publisher = leaf.publisher.clone();
        }
        if leaf.power_trend_score >= entry.power_trend_score {
            entry.power_trend_score = leaf.power_trend_score;
            entry.power_history = leaf.power_history;
        }
        entry.cpu_pct += leaf.cpu_pct;
        entry.memory_bytes += leaf.memory_bytes;
        entry.gpu_pct += leaf.gpu_pct;
        entry.disk_bps += leaf.disk_bps;
        entry.net_bps += leaf.net_bps;
        entry.power_usage = entry.power_usage.max(leaf.power_usage);
        entry.power_trend = entry.power_trend.max(leaf.power_trend);
        entry.children.push(leaf);
    }

    for group in by_key.values_mut() {
        group.status = if !group.children.is_empty()
            && group.children.iter().all(|c| c.status == ProcessStatus::Suspended)
        {
            ProcessStatus::Suspended
        } else if group.children.iter().any(|c| c.status == ProcessStatus::Efficiency) {
            ProcessStatus::Efficiency
        } else {
            ProcessStatus::Running
        };

        for child in &group.children {
            for p in &child.ports {
                if let Some(existing) = group.ports.iter_mut().find(|g| {
                    g.socket.local_port == p.socket.local_port && g.socket.proto == p.socket.proto
                }) {
                    existing.socket.listening |= p.socket.listening;
                    existing.bps += p.bps;
                } else {
                    group.ports.push(p.clone());
                }
            }
        }
        group
            .ports
            .sort_by_key(|p| (!p.socket.listening, p.socket.local_port, p.socket.proto as u8));
    }

    by_key.into_values().collect()
}

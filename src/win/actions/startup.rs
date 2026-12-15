use std::{
    ffi::OsStr,
    os::windows::{ffi::OsStrExt, process::CommandExt},
    path::Path,
    process::Command,
};

use windows::{
    Win32::System::{
        Registry::{
            HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_SET_VALUE, REG_BINARY, REG_DWORD,
            RegCloseKey, RegCreateKeyExW, RegSetValueExW,
        },
        SystemInformation::GetSystemTimeAsFileTime,
    },
    core::PCWSTR,
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StartupStatus {
    Enabled,
    Disabled,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StartupSource {
    RegistryRun { hklm: bool, wow64: bool, value_name: String },
    StartupFolder { all_users: bool, file_name: String },
    Packaged { package_family: String, task_id: String },
}

#[derive(Debug, Clone, Copy)]
pub struct TargetStartup<'a> {
    pub source: &'a StartupSource,
    pub status: StartupStatus,
    pub target_path: &'a str,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StartupActionAvailability {
    pub can_toggle: bool,
    pub disable_instead: bool,
    pub can_open_location: bool,
}

impl StartupActionAvailability {
    pub const NONE: Self =
        Self { can_toggle: false, disable_instead: false, can_open_location: false };
}

pub fn evaluate_targets(targets: &[TargetStartup<'_>]) -> StartupActionAvailability {
    if targets.is_empty() {
        return StartupActionAvailability::NONE;
    }

    let toggleable: Vec<_> = targets.iter().copied().filter(|t| can_toggle(t.source)).collect();
    let all_enabled =
        !toggleable.is_empty() && toggleable.iter().all(|t| t.status == StartupStatus::Enabled);

    let can_open_location = targets.len() == 1
        && !targets[0].target_path.is_empty()
        && Path::new(targets[0].target_path).exists();

    StartupActionAvailability {
        can_toggle: !toggleable.is_empty(),
        disable_instead: all_enabled,
        can_open_location,
    }
}

#[inline]
pub fn can_toggle(source: &StartupSource) -> bool {
    match source {
        // HKLM entries require elevation; enable only when running elevated or let the write attempt decide.
        StartupSource::RegistryRun { hklm, .. } => !hklm || is_elevated(),
        StartupSource::StartupFolder { all_users, .. } => !all_users || is_elevated(),
        StartupSource::Packaged { .. } => true,
    }
}

pub fn set_enabled(targets: &[TargetStartup<'_>], enable: bool) -> bool {
    let mut changed = false;
    for t in targets {
        if !can_toggle(t.source) {
            continue;
        }
        let ok = match t.source {
            StartupSource::RegistryRun { hklm, wow64, value_name } => {
                let root = if *hklm { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
                let subkey = if *wow64 {
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32"
                } else {
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
                };
                write_startup_approved(root, subkey, value_name, enable)
            }
            StartupSource::StartupFolder { all_users, file_name } => {
                let root = if *all_users { HKEY_LOCAL_MACHINE } else { HKEY_CURRENT_USER };
                let subkey = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder";
                write_startup_approved(root, subkey, file_name, enable)
            }
            StartupSource::Packaged { package_family, task_id } => {
                write_packaged_state(package_family, task_id, enable)
            }
        };
        changed |= ok;
    }
    changed
}

pub fn open_location(target_path: &str) {
    if target_path.is_empty() {
        return;
    }
    let path = Path::new(target_path);
    if !path.exists() {
        return;
    }
    let arg = format!("/select,\"{}\"", path.display());
    let _ = Command::new("explorer.exe").raw_arg(&arg).creation_flags(CREATE_NO_WINDOW).spawn();
}

fn write_startup_approved(root: HKEY, subkey: &str, value_name: &str, enable: bool) -> bool {
    let mut data = [0u8; 12];
    if enable {
        data[0] = 0x02;
    } else {
        data[0] = 0x03;
        let ft = unsafe { GetSystemTimeAsFileTime() };
        data[4..8].copy_from_slice(&ft.dwLowDateTime.to_le_bytes());
        data[8..12].copy_from_slice(&ft.dwHighDateTime.to_le_bytes());
    }
    set_reg_value(root, subkey, value_name, REG_BINARY, &data)
}

fn write_packaged_state(package_family: &str, task_id: &str, enable: bool) -> bool {
    let subkey = format!(
        r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData\{package_family}\{task_id}"
    );
    // 2 = Enabled, 1 = DisabledByUser
    let state: u32 = if enable { 2 } else { 1 };
    set_reg_value(HKEY_CURRENT_USER, &subkey, "State", REG_DWORD, &state.to_le_bytes())
}

fn set_reg_value(
    root: HKEY,
    subkey: &str,
    value_name: &str,
    val_type: windows::Win32::System::Registry::REG_VALUE_TYPE,
    bytes: &[u8],
) -> bool {
    let subkey_w = to_wide(subkey);
    let name_w = to_wide(value_name);
    let mut hkey = HKEY::default();
    let status = unsafe {
        RegCreateKeyExW(
            root,
            PCWSTR(subkey_w.as_ptr()),
            Some(0),
            PCWSTR::null(),
            Default::default(),
            KEY_SET_VALUE,
            None,
            &mut hkey,
            None,
        )
    };
    if status.is_err() {
        return false;
    }
    let write_res =
        unsafe { RegSetValueExW(hkey, PCWSTR(name_w.as_ptr()), Some(0), val_type, Some(bytes)) };
    unsafe {
        let _ = RegCloseKey(hkey);
    }
    write_res.is_ok()
}

fn is_elevated() -> bool {
    use windows::Win32::{
        Foundation::{CloseHandle, HANDLE},
        Security::{GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    unsafe {
        let mut token = HANDLE::default();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
            return false;
        }
        let mut elev = TOKEN_ELEVATION::default();
        let mut ret_len = 0u32;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            Some((&mut elev as *mut TOKEN_ELEVATION).cast()),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        )
        .is_ok();
        let _ = CloseHandle(token);
        ok && elev.TokenIsElevated != 0
    }
}

fn to_wide(s: &str) -> Vec<u16> {
    OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect()
}

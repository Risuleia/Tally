use std::collections::{HashMap, HashSet};

use windows::{
    Win32::System::Registry::{
        HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_EXPAND_SZ, REG_SZ, RegCloseKey,
        RegEnumValueW,
    },
    core::PWSTR,
};

use crate::win::{
    actions::startup::{StartupSource, StartupStatus}, startup::{
        PerfMetric, StartupEntry, entry_id, expand_env, file_name_or, format_filetime_local, open_key_read, read_startup_approved_map, resolve_telemetry, wide_cstr,
    },
};

pub fn collect_registry_runs(
    out: &mut Vec<StartupEntry>,
    seen: &mut HashSet<u64>,
    perf_map: &HashMap<String, PerfMetric>,
) {
    #[rustfmt::skip]
    const SPECS: &[(HKEY, bool, bool, &str)] = &[
        (HKEY_CURRENT_USER, false, false, r"Software\Microsoft\Windows\CurrentVersion\Run"),
        (HKEY_LOCAL_MACHINE, true, false, r"Software\Microsoft\Windows\CurrentVersion\Run"),
        (HKEY_LOCAL_MACHINE, true, true, r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Run"),
    ];

    let approved_hkcu = read_startup_approved_map(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    );
    let approved_hklm = read_startup_approved_map(
        HKEY_LOCAL_MACHINE,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
    );
    let approved_wow64 = read_startup_approved_map(
        HKEY_LOCAL_MACHINE,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run32",
    );

    for &(root, hklm, wow64, subkey) in SPECS {
        let approved = if !hklm {
            &approved_hkcu
        } else if wow64 {
            &approved_wow64
        } else {
            &approved_hklm
        };

        for (val_name, raw_cmd) in enum_string_values(root, subkey) {
            let cmd = expand_env(&raw_cmd).trim().to_owned();
            if cmd.is_empty() {
                continue;
            }
            let target_path = extract_exe_path(&cmd);
            let exe_name = file_name_or(&target_path, &val_name);
            let display_name =
                if exe_name.is_empty() { val_name.clone() } else { exe_name.clone() };

            let (status, disabled_ft) = match approved.get(&val_name.to_ascii_lowercase()) {
                Some(&(st, ft)) => (st, ft),
                None => (StartupStatus::Enabled, None),
            };

            let source = StartupSource::RegistryRun { hklm, wow64, value_name: val_name };
            let id = entry_id(&source);
            if !seen.insert(id) {
                continue;
            }

            let (impact, disk_io_bytes, cpu_ms) =
                resolve_telemetry(status, &target_path, &exe_name, perf_map);

            out.push(StartupEntry {
                id,
                name: display_name,
                exe_name,
                target_path,
                command_line: cmd,
                source,
                startup_type: "Registry",
                status,
                impact,
                disk_io_bytes: Some(disk_io_bytes),
                cpu_ms: Some(cpu_ms),
                disabled_filetime: disabled_ft,
                disabled_time_label: disabled_ft.map(format_filetime_local).unwrap_or_default(),
                package_aumid: None,
            });
        }
    }
}

fn enum_string_values(root: HKEY, subkey: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let Some(hkey) = open_key_read(root, subkey) else {
        return out;
    };

    let mut idx = 0u32;
    let mut name_buf = vec![0u16; 512];
    let mut data_buf = vec![0u8; 4096];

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

        if val_type == REG_SZ.0 || val_type == REG_EXPAND_SZ.0 {
            let name = String::from_utf16_lossy(&name_buf[..name_len as usize]);

            let u16_len = (data_len as usize) / 2;
            let words: Vec<u16> = data_buf[..u16_len * 2]
                .chunks_exact(2)
                .map(|c| u16::from_le_bytes([c[0], c[1]]))
                .collect();
            let val = wide_cstr(&words);

            out.push((name, val));
        }
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }

    out
}

fn extract_exe_path(cmd: &str) -> String {
    let trimmed = cmd.trim();
    if let Some(rest) = trimmed.strip_prefix('"') {
        if let Some((quoted, _)) = rest.split_once('"') {
            return quoted.to_owned();
        }
    }

    let lower = trimmed.to_ascii_lowercase();
    for ext in [".exe", ".bat", ".cmd", ".vbs", ".ps1", ".msc"] {
        if let Some(pos) = lower.find(ext) {
            let end = pos + ext.len();
            if end == trimmed.len() || trimmed.as_bytes()[end].is_ascii_whitespace() {
                return trimmed[..end].to_owned();
            }
        }
    }
    trimmed.split_whitespace().next().unwrap_or_default().to_owned()
}

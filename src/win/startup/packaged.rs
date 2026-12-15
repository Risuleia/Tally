use std::{collections::{HashMap, HashSet}, path::Path};

use windows::{
    Win32::{
        Storage::Packaging::Appx::{
            ClosePackageInfo, GetPackageApplicationIds, GetPackagePathByFullName,
            GetPackagesByPackageFamily, OpenPackageInfoByFullName,
        },
        System::Registry::{
            HKEY, HKEY_CURRENT_USER, REG_DWORD, REG_EXPAND_SZ, REG_SZ, REG_VALUE_TYPE, RegCloseKey,
            RegEnumKeyExW, RegQueryValueExW,
        },
    },
    core::{PCWSTR, PWSTR},
};

use crate::{
    util::to_wide, win::{
        actions::startup::{StartupSource, StartupStatus}, startup::{PerfMetric, StartupEntry, StartupImpact, entry_id, open_key_read, resolve_telemetry, wide_cstr},
    },
};

pub fn collect_packaged_tasks(
    out: &mut Vec<StartupEntry>,
    seen: &mut HashSet<u64>,
    perf_map: &HashMap<String, PerfMetric>,
) {
    const ROOT_SUBKEY: &str = r"Software\Classes\Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\SystemAppData";

    for pkg_family in enum_subkeys(HKEY_CURRENT_USER, ROOT_SUBKEY) {
        let pkg_key = format!(r"{ROOT_SUBKEY}\{pkg_family}");
        let (aumid, install_path) = resolve_package_info(&pkg_family);

        for task_id in enum_subkeys(HKEY_CURRENT_USER, &pkg_key) {
            let task_key = format!(r"{pkg_key}\{task_id}");
            let Some(state) = read_dword_value(HKEY_CURRENT_USER, &task_key, "State") else {
                continue;
            };
            let status = match state {
                2 | 4 => StartupStatus::Enabled,
                0 | 1 | 3 => StartupStatus::Disabled,
                _ => continue,
            };

            let fallback_name = pkg_family.split('_').next().unwrap_or(&pkg_family).to_owned();

            let source = StartupSource::Packaged { package_family: pkg_family.clone(), task_id };
            let id = entry_id(&source);
            if !seen.insert(id) {
                continue;
            }

            let (mut impact, disk_io_bytes, cpu_ms) =
                resolve_telemetry(status, &install_path, &fallback_name, perf_map);

            if status == StartupStatus::Enabled && impact == StartupImpact::NotMeasured {
                if let Some(raw_impact) =
                    read_dword_value(HKEY_CURRENT_USER, &task_key, "StartupImpact")
                {
                    impact = match raw_impact {
                        1 => StartupImpact::Low,
                        2 => StartupImpact::Medium,
                        3 => StartupImpact::High,
                        _ => StartupImpact::NotMeasured,
                    };
                }
            }

            out.push(StartupEntry {
                id,
                name: fallback_name,
                exe_name: String::new(),
                target_path: install_path.clone(),
                command_line: aumid.clone().unwrap_or_default(),
                source,
                startup_type: "Startup task",
                status,
                impact,
                disk_io_bytes: Some(disk_io_bytes),
                cpu_ms: Some(cpu_ms),
                disabled_filetime: None,
                disabled_time_label: String::new(),
                package_aumid: aumid.clone(),
            });
        }
    }
}

fn resolve_package_info(package_family: &str) -> (Option<String>, String) {
    use windows::Win32::System::Registry::HKEY_CLASSES_ROOT;

    const REPO_PACKAGES: &str =
        r"Local Settings\Software\Microsoft\Windows\CurrentVersion\AppModel\Repository\Packages";

    let (prefix, pub_id) = match package_family.rsplit_once('_') {
        Some((p, id)) => (p.to_ascii_lowercase(), format!("__{}", id.to_ascii_lowercase())),
        None => return (None, String::new()),
    };

    for full_name in enum_subkeys(HKEY_CLASSES_ROOT, REPO_PACKAGES) {
        let lower = full_name.to_ascii_lowercase();
        if !lower.starts_with(&prefix) || !lower.ends_with(&pub_id) {
            continue;
        }
        if lower.as_bytes().get(prefix.len()) != Some(&b'_') {
            continue;
        }

        let pkg_subkey = format!(r"{REPO_PACKAGES}\{full_name}");
        let install_path = read_string_value(HKEY_CLASSES_ROOT, &pkg_subkey, "PackageRootFolder")
            .unwrap_or_default();

        let apps_subkey = format!(r"{pkg_subkey}\Applications");
        let mut aumid =
            enum_subkeys(HKEY_CLASSES_ROOT, &apps_subkey).into_iter().find(|k| k.contains('!'));

        if aumid.is_none() && !install_path.is_empty() {
            let manifest_path = Path::new(&install_path).join("AppxManifest.xml");
            if let Ok(xml) = std::fs::read_to_string(&manifest_path) {
                if let Some(app_id) = extract_manifest_app_id(&xml) {
                    aumid = Some(format!("{package_family}!{app_id}"));
                }
            }
        }

        return (aumid, install_path);
    }

    (None, String::new())
}

fn extract_manifest_app_id(xml: &str) -> Option<String> {
    let app_tag_pos = xml.find("<Application ")?;
    let rest = &xml[app_tag_pos..];
    let tag_end = rest.find('>')?;
    let tag = &rest[..tag_end];

    let id_pos = tag.find("Id=")?;
    let after_eq = &tag[id_pos + 3..];
    let quote = after_eq.chars().next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let inner = &after_eq[1..];
    let end_quote = inner.find(quote)?;
    let app_id = inner[..end_quote].trim();
    (!app_id.is_empty()).then(|| app_id.to_owned())
}

fn read_string_value(root: HKEY, subkey: &str, name: &str) -> Option<String> {
    let hkey = open_key_read(root, subkey)?;
    let name_w = to_wide(name);

    let mut val_type = REG_VALUE_TYPE::default();
    let mut buf = vec![0u8; 1024];
    let mut len = buf.len() as u32;

    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
    }
    .is_ok();

    unsafe {
        let _ = RegCloseKey(hkey);
    }

    if !ok || (val_type != REG_SZ && val_type != REG_EXPAND_SZ) {
        return None;
    }

    let words: Vec<u16> = buf[..(len as usize / 2) * 2]
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();

    Some(wide_cstr(&words))
}

fn enum_subkeys(root: HKEY, subkey: &str) -> Vec<String> {
    let mut out = Vec::new();
    let Some(hkey) = open_key_read(root, subkey) else {
        return out;
    };

    let mut idx = 0u32;
    let mut name_buf = vec![0u16; 512];
    loop {
        let mut name_len = name_buf.len() as u32;
        let status = unsafe {
            RegEnumKeyExW(
                hkey,
                idx,
                Some(PWSTR(name_buf.as_mut_ptr())),
                &mut name_len,
                None,
                Some(PWSTR::null()),
                None,
                None,
            )
        };

        if status.is_err() {
            break;
        }

        idx += 1;
        out.push(String::from_utf16_lossy(&name_buf[..name_len as usize]));
    }

    unsafe {
        let _ = RegCloseKey(hkey);
    }

    out
}

fn read_dword_value(root: HKEY, subkey: &str, name: &str) -> Option<u32> {
    let hkey = open_key_read(root, subkey)?;
    let name_w = to_wide(name);

    let mut val_type = REG_VALUE_TYPE::default();
    let mut buf = [0u8; 4];
    let mut len = 4u32;

    let ok = unsafe {
        RegQueryValueExW(
            hkey,
            PCWSTR(name_w.as_ptr()),
            None,
            Some(&mut val_type),
            Some(buf.as_mut_ptr()),
            Some(&mut len),
        )
    }
    .is_ok();

    unsafe {
        let _ = RegCloseKey(hkey);
    }

    (ok && val_type == REG_DWORD && len == 4).then(|| u32::from_le_bytes(buf))
}

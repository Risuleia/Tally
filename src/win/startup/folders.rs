use std::{
    collections::{HashMap, HashSet}, ffi::OsStr, os::windows::{ffi::OsStrExt, fs::MetadataExt}, path::{Path, PathBuf},
};

use windows::{
    Win32::{
        Foundation::MAX_PATH,
        Storage::FileSystem::WIN32_FIND_DATAW,
        System::{
            Com::{
                CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
                CoUninitialize, IPersistFile, STGM_READ,
            },
            Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE},
        },
        UI::Shell::{
            FOLDERID_CommonStartup, FOLDERID_Startup, IShellLinkW, KNOWN_FOLDER_FLAG,
            SHGetKnownFolderPath, ShellLink,
        },
    },
    core::{GUID, Interface, PCWSTR},
};

use crate::win::{
    actions::startup::{StartupSource, StartupStatus}, startup::{
        PerfMetric, StartupEntry, entry_id, expand_env, file_name_or, format_filetime_local, read_startup_approved_map, resolve_telemetry, wide_cstr,
    },
};

pub fn collect_startup_folders(
    out: &mut Vec<StartupEntry>,
    seen: &mut HashSet<u64>,
    perf_map: &HashMap<String, PerfMetric>,
) {
    let folders = [
        (false, known_folder_path(&FOLDERID_Startup)),
        (true, known_folder_path(&FOLDERID_CommonStartup)),
    ];

    let approved_user = read_startup_approved_map(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
    );
    let approved_common = read_startup_approved_map(
        HKEY_LOCAL_MACHINE,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\StartupFolder",
    );

    let com_init = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok() };

    for (all_users, dir_opt) in folders {
        let Some(dir) = dir_opt else {
            continue;
        };
        let Ok(read_dir) = std::fs::read_dir(&dir) else {
            continue;
        };
        let approved = if all_users { &approved_common } else { &approved_user };

        for entry in read_dir.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                continue;
            }

            const FILE_ATTRIBUTE_HIDDEN: u32 = 0x2;
            const FILE_ATTRIBUTE_SYSTEM: u32 = 0x4;
            let attrs = meta.file_attributes();
            if (attrs & (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM))
                == (FILE_ATTRIBUTE_HIDDEN | FILE_ATTRIBUTE_SYSTEM)
            {
                continue;
            }

            let Some(file_name_os) = path.file_name() else {
                continue;
            };
            let file_name = file_name_os.to_string_lossy().into_owned();
            if file_name.eq_ignore_ascii_case("desktop.ini") {
                continue;
            }

            let is_lnk = path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("lnk"));

            let (target_path, command_line) = if is_lnk {
                match resolve_shortcut(&path) {
                    Some((tgt, args)) if !tgt.is_empty() => {
                        let cmd = if args.is_empty() {
                            format!("\"{tgt}\"")
                        } else {
                            format!("\"{tgt}\" {args}")
                        };
                        (tgt, cmd)
                    }
                    _ => {
                        let p = path.to_string_lossy().into_owned();
                        (p.clone(), p)
                    }
                }
            } else {
                let p = path.to_string_lossy().into_owned();
                (p.clone(), p)
            };

            let exe_name = file_name_or(&target_path, &file_name);
            let display_name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .filter(|s| !s.is_empty())
                .unwrap_or(&file_name)
                .to_owned();

            let (status, disabled_ft) = match approved.get(&file_name.to_ascii_lowercase()) {
                Some(&(st, ft)) => (st, ft),
                None => (StartupStatus::Enabled, None),
            };

            let source = StartupSource::StartupFolder { all_users, file_name };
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
                command_line,
                source,
                startup_type: "Startup folder",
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

    if com_init {
        unsafe { CoUninitialize() };
    }
}

fn resolve_shortcut(lnk_path: &Path) -> Option<(String, String)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let persist: IPersistFile = link.cast().ok()?;
        let wide = to_wide_os(lnk_path.as_os_str());
        persist.Load(PCWSTR(wide.as_ptr()), STGM_READ).ok()?;

        let mut target_buf = [0u16; MAX_PATH as usize];
        let mut find_data = WIN32_FIND_DATAW::default();
        let target = if link.GetPath(&mut target_buf, &mut find_data, 0).is_ok() {
            wide_cstr(&target_buf)
        } else {
            String::new()
        };

        let mut args_buf = [0u16; 1024];
        let args = if link.GetArguments(&mut args_buf).is_ok() {
            wide_cstr(&args_buf)
        } else {
            String::new()
        };

        Some((expand_env(&target), args))
    }
}

fn known_folder_path(folder_id: &GUID) -> Option<PathBuf> {
    unsafe {
        let pwstr = SHGetKnownFolderPath(folder_id, KNOWN_FOLDER_FLAG(0), None).ok()?;
        let s = pwstr.to_string().ok();
        windows::Win32::System::Com::CoTaskMemFree(Some(pwstr.0.cast()));
        s.map(PathBuf::from)
    }
}

fn to_wide_os(s: &OsStr) -> Vec<u16> {
    s.encode_wide().chain(std::iter::once(0)).collect()
}

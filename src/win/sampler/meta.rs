use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::ptr;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::core::PWSTR;

use super::process::ProcKey;
use crate::sys::app_meta::{AppMeta, MetaCache as AppMetaCache};

const PROCESS_COMMAND_LINE_INFORMATION: u32 = 60;
const STATUS_INFO_LENGTH_MISMATCH: i32 = 0xC000_0004u32 as i32;
const STATUS_BUFFER_OVERFLOW: i32 = 0x8000_0005u32 as i32;
const STATUS_BUFFER_TOO_SMALL: i32 = 0xC000_0023u32 as i32;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtQueryInformationProcess(
        process_handle: HANDLE,
        process_information_class: u32,
        process_information: *mut c_void,
        process_information_length: u32,
        return_length: *mut u32,
    ) -> i32;
}

#[repr(C)]
struct UnicodeString {
    length: u16,
    maximum_length: u16,
    buffer: *const u16,
}

#[derive(Default)]
struct InstanceEntry {
    exe_path: Option<Option<String>>,
    command_line: Option<Option<String>>,
    app_meta: Option<AppMeta>,
}

pub(super) struct ResolvedMeta<'a> {
    pub exe_path: Option<&'a str>,
    pub command_line: Option<&'a str>,
    pub app: &'a AppMeta,
}

#[derive(Default)]
pub(super) struct MetaResolver {
    instances: HashMap<ProcKey, InstanceEntry>,
    app_cache: AppMetaCache,
}

impl MetaResolver {
    pub(super) fn new() -> Self {
        Self::default()
    }

    pub(super) fn resolve(
        &mut self,
        key: ProcKey,
        fallback_name: &str,
        want_cmdline: bool,
    ) -> ResolvedMeta<'_> {
        let entry = self.instances.entry(key).or_default();

        if entry.exe_path.is_none() {
            entry.exe_path = Some(query_exe_path(key.pid));
        }

        if want_cmdline && entry.command_line.is_none() {
            entry.command_line = Some(query_command_line(key.pid));
        }

        let exe_path = entry.exe_path.as_ref().and_then(|o| o.as_deref());
        if entry.app_meta.is_none() {
            let path_str = exe_path.unwrap_or("");
            entry.app_meta =
                Some(self.app_cache.get_or_resolve_for_pid(key.pid, path_str, fallback_name));
        }

        ResolvedMeta {
            exe_path: entry.exe_path.as_ref().and_then(|o| o.as_deref()),
            command_line: entry.command_line.as_ref().and_then(|o| o.as_deref()),
            app: entry.app_meta.as_ref().expect("populated above"),
        }
    }

    pub(super) fn retain_alive(&mut self, alive: &HashSet<ProcKey>) {
        self.instances.retain(|k, _| alive.contains(k));
    }
}

fn query_exe_path(pid: u32) -> Option<String> {
    if pid == 0 || pid == 4 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;
    let mut buf = vec![0u16; 1024];
    let mut len = buf.len() as u32;
    let ok = unsafe {
        QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
    };
    unsafe {
        let _ = CloseHandle(handle);
    }
    if ok.is_err() || len == 0 {
        None
    } else {
        Some(String::from_utf16_lossy(&buf[..len as usize]))
    }
}

fn query_command_line(pid: u32) -> Option<String> {
    if pid == 0 || pid == 4 {
        return None;
    }
    let handle = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }.ok()?;

    let mut needed = 0u32;
    let mut status = unsafe {
        NtQueryInformationProcess(
            handle,
            PROCESS_COMMAND_LINE_INFORMATION,
            ptr::null_mut(),
            0,
            &mut needed,
        )
    };

    let mut buf = vec![0u8; needed.max(256) as usize];
    for _ in 0..3 {
        if status != STATUS_INFO_LENGTH_MISMATCH
            && status != STATUS_BUFFER_OVERFLOW
            && status != STATUS_BUFFER_TOO_SMALL
        {
            break;
        }
        buf.resize((needed as usize).max(buf.len() * 2), 0);
        status = unsafe {
            NtQueryInformationProcess(
                handle,
                PROCESS_COMMAND_LINE_INFORMATION,
                buf.as_mut_ptr().cast(),
                buf.len() as u32,
                &mut needed,
            )
        };
    }

    unsafe {
        let _ = CloseHandle(handle);
    }

    if status != 0 || buf.len() < size_of::<UnicodeString>() {
        return None;
    }

    let us = unsafe { ptr::read_unaligned(buf.as_ptr().cast::<UnicodeString>()) };
    if us.buffer.is_null() || us.length == 0 {
        return None;
    }

    let units = (us.length / 2) as usize;
    let slice = unsafe { std::slice::from_raw_parts(us.buffer, units) };
    let text = String::from_utf16_lossy(slice).trim().to_owned();
    (!text.is_empty()).then_some(text)
}

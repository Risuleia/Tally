use std::{os::windows::process::CommandExt, process::Command};

use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0},
        System::Threading::{
            GetCurrentProcessId, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS, OpenProcess,
            PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
            PROCESS_POWER_THROTTLING_STATE, PROCESS_SET_INFORMATION, PROCESS_SUSPEND_RESUME,
            PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, ProcessPowerThrottling, SetPriorityClass,
            SetProcessInformation, TerminateProcess, WaitForSingleObject,
        },
    },
    core::NTSTATUS,
};

use crate::win::sampler::ProcessStatus;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Critical executables that should never be killed, suspended, or throttled from the task list
const PROTECTED_IMAGES: &[&str] = &[
    "system idle process",
    "system",
    "registry",
    "smss.exe",
    "csrss.exe",
    "wininit.exe",
    "services.exe",
    "lsass.exe",
    "lsaiso.exe",
    "winlogon.exe",
    "dwm.exe",
    "fontdrvhost.exe",
    "memory compression",
];

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSuspendProcess(process_handle: HANDLE) -> NTSTATUS;
    fn NtResumeProcess(process_handle: HANDLE) -> NTSTATUS;
}

#[derive(Debug, Clone, Copy)]
pub struct TargetProcess<'a> {
    pub pid: u32,
    pub exe_name: &'a str,
    pub image_path: &'a str,
    pub status: ProcessStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrimaryAction {
    End,
    Restart,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ActionAvailability {
    pub primary: PrimaryAction,
    pub can_primary: bool,
    pub can_suspend: bool,
    pub resume_instead: bool,
    pub can_efficiency: bool,
    pub disable_efficiency: bool,
}

impl ActionAvailability {
    pub const NONE: Self = Self {
        primary: PrimaryAction::End,
        can_primary: false,
        can_suspend: false,
        resume_instead: false,
        can_efficiency: false,
        disable_efficiency: false,
    };
}

#[inline]
pub fn is_protected(pid: u32, exe_name: &str) -> bool {
    if pid <= 4 || pid == unsafe { GetCurrentProcessId() } {
        return true;
    }
    let lower = exe_name.to_ascii_lowercase();
    PROTECTED_IMAGES.iter().any(|&p| p == lower)
}

pub fn is_restartable(exe_name: &str, image_path: &str) -> bool {
    if !exe_name.eq_ignore_ascii_case("explorer.exe") {
        return false;
    }
    if image_path.is_empty() {
        return true;
    }
    let sys_root = std::env::var("SystemRoot")
        .unwrap_or_else(|_| r"C:\Windows".to_owned())
        .to_ascii_lowercase();
    image_path.to_ascii_lowercase() == format!(r"{sys_root}\explorer.exe")
}

#[inline]
pub fn can_end(proc: TargetProcess<'_>) -> bool {
    !is_protected(proc.pid, proc.exe_name) && !is_restartable(proc.exe_name, proc.image_path)
}

#[inline]
pub fn can_suspend(proc: TargetProcess<'_>) -> bool {
    !is_protected(proc.pid, proc.exe_name) && !is_restartable(proc.exe_name, proc.image_path)
}

#[inline]
pub fn can_efficiency(proc: TargetProcess<'_>) -> bool {
    !is_protected(proc.pid, proc.exe_name)
        && !is_restartable(proc.exe_name, proc.image_path)
        && proc.status != ProcessStatus::Suspended
}

pub fn evaluate_targets(targets: &[TargetProcess<'_>]) -> ActionAvailability {
    if targets.is_empty() {
        return ActionAvailability::NONE;
    }

    let all_restartable = targets.iter().all(|&t| is_restartable(t.exe_name, t.image_path));
    if all_restartable {
        return ActionAvailability {
            primary: PrimaryAction::Restart,
            can_primary: true,
            can_suspend: false,
            resume_instead: false,
            can_efficiency: false,
            disable_efficiency: false,
        };
    }

    let any_endable = targets.iter().any(|&t| can_end(t));
    let suspendable: Vec<_> = targets.iter().copied().filter(|&t| can_suspend(t)).collect();
    let all_suspended =
        !suspendable.is_empty() && suspendable.iter().all(|t| t.status == ProcessStatus::Suspended);

    let eff_eligible: Vec<_> = targets.iter().copied().filter(|&t| can_efficiency(t)).collect();
    let all_efficiency = !eff_eligible.is_empty()
        && eff_eligible.iter().all(|t| t.status == ProcessStatus::Efficiency);

    ActionAvailability {
        primary: PrimaryAction::End,
        can_primary: any_endable,
        can_suspend: !suspendable.is_empty(),
        resume_instead: all_suspended,
        can_efficiency: !eff_eligible.is_empty(),
        disable_efficiency: all_efficiency,
    }
}

pub fn end_processes(pids: &[u32]) {
    let self_pid = unsafe { GetCurrentProcessId() };
    for &pid in pids {
        if pid <= 4 || pid == self_pid {
            continue;
        }
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE, false, pid) {
                let _ = TerminateProcess(h, 1);
                let _ = CloseHandle(h);
            }
        }
    }
}

pub fn restart_explorer(pids: &[u32]) {
    let sys_root = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    let explorer = format!(r"{sys_root}\explorer.exe");

    for &pid in pids {
        if pid <= 4 {
            continue;
        }
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, pid) {
                let _ = TerminateProcess(h, 1);
                let _ = WaitForSingleObject(h, 3_000) == WAIT_OBJECT_0;
                let _ = CloseHandle(h);
            }
        }
    }

    let _ = Command::new(&explorer).current_dir(&sys_root).creation_flags(CREATE_NO_WINDOW).spawn();
}

pub fn set_suspended(pids: &[u32], suspend: bool) {
    let self_pid = unsafe { GetCurrentProcessId() };
    for &pid in pids {
        if pid <= 4 || pid == self_pid {
            continue;
        }
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SUSPEND_RESUME, false, pid) {
                let _ = if suspend { NtSuspendProcess(h) } else { NtResumeProcess(h) };
                let _ = CloseHandle(h);
            }
        }
    }
}

pub fn set_efficiency_mode(pids: &[u32], enable: bool) {
    let self_pid = unsafe { GetCurrentProcessId() };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        StateMask: if enable { PROCESS_POWER_THROTTLING_EXECUTION_SPEED } else { 0 },
    };
    let priority = if enable { IDLE_PRIORITY_CLASS } else { NORMAL_PRIORITY_CLASS };

    for &pid in pids {
        if pid <= 4 || pid == self_pid {
            continue;
        }
        unsafe {
            if let Ok(h) = OpenProcess(PROCESS_SET_INFORMATION, false, pid) {
                let _ = SetProcessInformation(
                    h,
                    ProcessPowerThrottling,
                    (&state as *const PROCESS_POWER_THROTTLING_STATE).cast(),
                    std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
                );
                let _ = SetPriorityClass(h, priority);
                let _ = CloseHandle(h);
            }
        }
    }
}

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;

use gpui::{Rgba, rgba};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, REG_DWORD, RRF_RT_REG_DWORD, RegCloseKey,
    RegGetValueW, RegOpenKeyExW,
};
use windows::core::PCWSTR;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ThemeMode {
    #[default]
    System,
    Dark,
    Light,
}

impl ThemeMode {
    pub fn next(self) -> Self {
        match self {
            Self::System => Self::Dark,
            Self::Dark => Self::Light,
            Self::Light => Self::System,
        }
    }
}

pub fn system_prefers_light() -> bool {
    let subkey: Vec<u16> =
        OsStr::new(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize")
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();
    let value: Vec<u16> =
        OsStr::new("AppsUseLightTheme").encode_wide().chain(std::iter::once(0)).collect();

    let mut hkey = HKEY::default();
    let opened = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            KEY_QUERY_VALUE,
            &mut hkey,
        )
        .is_ok()
    };
    if !opened {
        return false;
    }

    let mut data: u32 = 0;
    let mut data_size = size_of::<u32>() as u32;
    let mut reg_type = REG_DWORD;
    let ok = unsafe {
        RegGetValueW(
            hkey,
            None,
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            Some(&mut reg_type),
            Some((&mut data as *mut u32).cast()),
            Some(&mut data_size),
        )
        .is_ok()
    };
    unsafe {
        let _ = RegCloseKey(hkey);
    }

    ok && data != 0
}

#[derive(Clone, Copy)]
pub struct Theme {
    pub backdrop: Rgba,
    pub chrome: Rgba,
    pub glass_well: Rgba,
    pub pill: Rgba,
    pub hairline: Rgba,
    pub hairline_strong: Rgba,
    pub row_hover: Rgba,
    pub row_selected: Rgba,
    pub text_primary: Rgba,
    pub text_secondary: Rgba,
    pub text_muted: Rgba,
    pub accent: Rgba,
    pub warn: Rgba,
    pub danger: Rgba,
}

impl Theme {
    #[inline]
    pub fn from_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::System => {
                if system_prefers_light() {
                    Self::light()
                } else {
                    Self::dark()
                }
            }
            ThemeMode::Dark => Self::dark(),
            ThemeMode::Light => Self::light(),
        }
    }

    #[inline]
    pub fn dark() -> Self {
        Self {
            backdrop: rgba(0x0b0e1466),
            chrome: rgba(0x161b2452),
            glass_well: rgba(0x090c1240),
            pill: rgba(0x1c222e6b),
            hairline: rgba(0xffffff14),
            hairline_strong: rgba(0xffffff29),
            row_hover: rgba(0xffffff12),
            row_selected: rgba(0xffffff22),
            text_primary: rgba(0xf4f6faff),
            text_secondary: rgba(0xd6dce6ff),
            text_muted: rgba(0x9aa3b2ff),
            accent: rgba(0x5eead4ff),
            warn: rgba(0xfbbf24ff),
            danger: rgba(0xf87171ff),
        }
    }

    #[inline]
    pub fn light() -> Self {
        Self {
            backdrop: rgba(0xeef2f66b),
            chrome: rgba(0xffffff66),
            glass_well: rgba(0xdbe3ee4d),
            pill: rgba(0xffffff8c),
            hairline: rgba(0x0f172a14),
            hairline_strong: rgba(0x0f172a24),
            row_hover: rgba(0x0f172a0d),
            row_selected: rgba(0x0f172a1a),
            text_primary: rgba(0x0f172aff),
            text_secondary: rgba(0x334155ff),
            text_muted: rgba(0x64748bff),
            accent: rgba(0x0d9488ff),
            warn: rgba(0xd97706ff),
            danger: rgba(0xdc2626ff),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeatLevel {
    None,
    Low,
    Med,
    High,
}

impl HeatLevel {
    pub const fn cpu(pct: f32) -> Self {
        if pct >= 30.0 {
            Self::High
        } else if pct >= 10.0 {
            Self::Med
        } else if pct >= 1.0 {
            Self::Low
        } else {
            Self::None
        }
    }

    pub fn memory(bytes: u64, total_ram_bytes: u64) -> Self {
        if total_ram_bytes == 0 {
            return Self::None;
        }
        let pct = (bytes as f64 / total_ram_bytes as f64) * 100.0;
        if pct >= 25.0 {
            Self::High
        } else if pct >= 10.0 {
            Self::Med
        } else if pct >= 2.0 {
            Self::Low
        } else {
            Self::None
        }
    }

    pub const fn disk(bps: u64) -> Self {
        const KB: u64 = 1024;
        const MB: u64 = 1024 * KB;
        if bps >= 10 * MB {
            Self::High
        } else if bps >= MB {
            Self::Med
        } else if bps >= 100 * KB {
            Self::Low
        } else {
            Self::None
        }
    }

    pub const fn network(bytes_per_sec: u64) -> Self {
        let bits = bytes_per_sec.saturating_mul(8);
        if bits >= 10_000_000 {
            Self::High
        } else if bits >= 1_000_000 {
            Self::Med
        } else if bits >= 100_000 {
            Self::Low
        } else {
            Self::None
        }
    }

    pub const fn gpu(pct: f32) -> Self {
        Self::cpu(pct)
    }

    pub const fn power(level: crate::win::sampler::PowerLevel) -> Self {
        use crate::win::sampler::PowerLevel;
        match level {
            PowerLevel::VeryLow => Self::None,
            PowerLevel::Low => Self::Low,
            PowerLevel::Moderate => Self::Med,
            PowerLevel::High | PowerLevel::VeryHigh => Self::High,
        }
    }
}

pub fn heat_bg(level: HeatLevel, t: Theme) -> Option<Rgba> {
    let (mut color, a) = match level {
        HeatLevel::None => return None,
        HeatLevel::Low => (t.accent, 0.10),
        HeatLevel::Med => (t.warn, 0.16),
        HeatLevel::High => (t.danger, 0.22),
    };
    color.a = a;
    Some(color)
}

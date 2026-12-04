//! Colours, system theme detection and DPI helpers.

use crate::util::wide;
use windows::core::{w, PCSTR, PCWSTR};
use windows::Win32::Foundation::{BOOL, HWND};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::SetWindowTheme;

pub const BG: u32 = 0xFF1E1F22;
pub const HOVER: u32 = 0xFF2E3136;
pub const BORDER: u32 = 0xFF35383D;
pub const TEXT: u32 = 0xFFF2F3F5;
pub const TEXT_MUTED: u32 = 0xFF9BA1A6;
pub const ACCENT: u32 = 0xFF4C9AFF;
pub const OK: u32 = 0xFF4ADE80;
pub const WARN: u32 = 0xFFFBBF24;
pub const DANGER: u32 = 0xFFF87171;

pub const FONT: &str = "Segoe UI";

/// Colour for a battery percentage.
pub fn level_color(percent: u8, charging: bool) -> u32 {
    if charging {
        ACCENT
    } else if percent <= 15 {
        DANGER
    } else if percent <= 35 {
        WARN
    } else {
        OK
    }
}

fn personalize_value(name: &str) -> Option<u32> {
    unsafe {
        let path = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
        let value = wide(name);
        let mut data = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        let mut kind = REG_VALUE_TYPE::default();
        let rc = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(path.as_ptr()),
            PCWSTR(value.as_ptr()),
            RRF_RT_REG_DWORD,
            Some(&mut kind),
            Some(&mut data as *mut u32 as *mut std::ffi::c_void),
            Some(&mut size),
        );
        if rc.is_ok() {
            Some(data)
        } else {
            None
        }
    }
}

/// True when Windows applications use the light theme.
pub fn app_uses_light_theme() -> bool {
    personalize_value("AppsUseLightTheme").unwrap_or(1) != 0
}

/// True when the taskbar sits on a light background.
pub fn taskbar_is_light() -> bool {
    personalize_value("SystemUsesLightTheme").unwrap_or(1) != 0
}

/// Colour for glyphs drawn inside the notification area.
pub fn tray_glyph_color() -> u32 {
    if taskbar_is_light() {
        0xFF1A1A1A
    } else {
        0xFFFFFFFF
    }
}

pub fn scale_for(dpi: u32) -> f32 {
    if dpi == 0 {
        1.0
    } else {
        dpi as f32 / 96.0
    }
}

/// Convert device independent pixels to physical pixels.
pub fn dip(v: f32, scale: f32) -> i32 {
    (v * scale).round() as i32
}
/// Convert an ARGB colour to a GDI COLORREF (0x00BBGGRR).
pub fn to_colorref(argb: u32) -> u32 {
    let r = (argb >> 16) & 0xFF;
    let g = (argb >> 8) & 0xFF;
    let b = argb & 0xFF;
    (b << 16) | (g << 8) | r
}

/// Ask uxtheme for dark common controls (ordinal 135 / SetPreferredAppMode).
pub fn apply_dark_app_mode() {
    unsafe {
        let Ok(lib) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        if let Some(proc) = GetProcAddress(lib, PCSTR(135 as *const u8)) {
            let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc);
            f(if app_uses_light_theme() { 0 } else { 2 });
        }
    }
}

/// Opt a single window into the dark control theme (ordinal 104).
pub fn allow_dark(hwnd: HWND) {
    if app_uses_light_theme() {
        return;
    }
    unsafe {
        let Ok(lib) = LoadLibraryW(w!("uxtheme.dll")) else {
            return;
        };
        if let Some(proc) = GetProcAddress(lib, PCSTR(104 as *const u8)) {
            let f: unsafe extern "system" fn(HWND, BOOL) -> BOOL = std::mem::transmute(proc);
            let _ = f(hwnd, BOOL(1));
        }
        let _ = SetWindowTheme(hwnd, w!("DarkMode_Explorer"), PCWSTR::null());
    }
}

//! Application state, the scan worker, notification-area coordination and menus.

use std::collections::HashSet;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetSystemMetricsForDpi};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{Config, IconStyle};
use crate::devices::{self, Device, DeviceKind};
use crate::icon;
use crate::panel;
use crate::settings;
use crate::theme;
use crate::tray;
use crate::util::{ellipsize, wide};

/// Upper bound on notification-area icons so the tray never floods.
pub const MAX_SLOTS: usize = 4;
/// A scan that runs longer than this is considered wedged.
pub const WATCHDOG: Duration = Duration::from_secs(20);

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    Settings,
    Refresh,
    Exit,
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub rect: RECT,
    pub action: Action,
}

#[derive(Clone)]
pub struct TraySlot {
    pub id: u32,
    pub icon: HICON,
}

pub struct Shared {
    pub result: Mutex<Option<Vec<Device>>>,
    pub busy: AtomicBool,
    pub started: Mutex<Instant>,
}

pub struct App {
    pub hwnd: HWND,
    pub panel: HWND,
    pub cfg: Config,
    pub scale: f32,
    pub devices: Vec<Device>,
    pub tray: Vec<TraySlot>,
    pub panel_visible: bool,
    pub panel_pos: POINT,
    pub panel_hits: Vec<Hit>,
    pub hover: Option<usize>,
    pub shared: Arc<Shared>,
    pub scanned_once: bool,
    pub alerted: HashSet<String>,
    pub quit: bool,
}

static mut APP: *mut App = null_mut();

pub fn app() -> &'static mut App {
    unsafe { &mut *APP }
}

pub fn install(a: App) {
    unsafe {
        APP = Box::into_raw(Box::new(a));
    }
}

pub fn instance_handle() -> HINSTANCE {
    unsafe { GetModuleHandleW(None).unwrap_or_default().into() }
}

pub fn share() -> Arc<Shared> {
    Arc::new(Shared {
        result: Mutex::new(None),
        busy: AtomicBool::new(false),
        started: Mutex::new(Instant::now()),
    })
}

pub fn spawn_scan(a: &App) {
    let shared = a.shared.clone();
    let hwnd_val = a.hwnd.0 as isize;
    shared.busy.store(true, Ordering::SeqCst);
    if let Ok(mut started) = shared.started.lock() {
        *started = Instant::now();
    }
    std::thread::spawn(move || {
        let found = devices::scan();
        if let Ok(mut slot) = shared.result.lock() {
            *slot = Some(found);
        }
        shared.busy.store(false, Ordering::SeqCst);
        unsafe {
            let hwnd = HWND(hwnd_val as *mut c_void);
            let _ = PostMessageW(hwnd, tray::WM_SCAN_DONE, WPARAM(0), LPARAM(0));
        }
    });
}

/// Start a scan unless one is already running and still healthy.
pub fn refresh(a: &mut App) {
    let busy = a.shared.busy.load(Ordering::SeqCst);
    if busy {
        let elapsed = a
            .shared
            .started
            .lock()
            .map(|s| s.elapsed())
            .unwrap_or_default();
        if elapsed < WATCHDOG {
            return;
        }
        a.shared.busy.store(false, Ordering::SeqCst);
    }
    spawn_scan(a);
}

pub fn take_results(a: &mut App) -> bool {
    let Ok(mut slot) = a.shared.result.lock() else {
        return false;
    };
    let Some(found) = slot.take() else {
        return false;
    };
    drop(slot);
    a.devices = found;
    a.scanned_once = true;
    true
}

pub fn quit(a: &mut App) {
    for slot in a.tray.drain(..) {
        tray::remove(a.hwnd, slot.id);
        unsafe {
            let _ = DestroyIcon(slot.icon);
        }
    }
    panel::hide(a);
    a.quit = true;
    unsafe {
        PostQuitMessage(0);
    }
}

pub fn perform(a: &mut App, action: Action) {
    match action {
        Action::Settings => {
            panel::hide(a);
            settings::open(a);
        }
        Action::Refresh => refresh(a),
        Action::Exit => quit(a),
    }
}

pub fn sync(a: &mut App) {
    let dpi = unsafe { GetDpiForSystem() };
    a.scale = theme::scale_for(dpi);
    let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, dpi) }.max(16);
    let style = a.cfg.icon_style;
    let visible: Vec<Device> = a
        .devices
        .iter()
        .filter(|d| d.kind.allowed(&a.cfg))
        .cloned()
        .collect();

    let mut wanted: Vec<(String, HICON)> = Vec::new();

    if visible.is_empty() {
        // Keep one icon around even with nothing to report, otherwise there is
        // no way to reach the menu (or quit) from the notification area.
        if let Some(hicon) = icon::tray_icon(DeviceKind::Other, style, None, false, size) {
            wanted.push(("Wireless Battery Monitor — no devices".to_string(), hicon));
        }
    } else if a.cfg.individual_icons {
        for device in visible.iter().take(MAX_SLOTS) {
            let hicon =
                match icon::tray_icon(device.kind, style, device.percent, device.charging, size) {
                    Some(hicon) => hicon,
                    None => continue,
                };
            wanted.push((device_tip(device), hicon));
        }
    } else if let Some(worst) = visible.iter().min_by_key(|d| d.percent.unwrap_or(255)) {
        if let Some(hicon) = icon::tray_icon(worst.kind, style, worst.percent, worst.charging, size)
        {
            wanted.push((summary_tip(&visible), hicon));
        }
    }

    reconcile(a, wanted);
    notify_low_battery(a, &visible);
}

fn device_tip(device: &Device) -> String {
    let mut tip = format!("{} — {}", device.name, icon::percent_text(device.percent));
    if device.charging {
        tip.push_str(" (charging)");
    }
    ellipsize(&tip, 120)
}

fn summary_tip(visible: &[Device]) -> String {
    let mut tip = String::new();
    for device in visible.iter().take(6) {
        if !tip.is_empty() {
            tip.push('\n');
        }
        tip.push_str(&format!(
            "{} {}",
            device.name,
            icon::percent_text(device.percent)
        ));
    }
    if tip.is_empty() {
        "Wireless Battery Monitor".to_string()
    } else {
        ellipsize(&tip, 120)
    }
}

fn reconcile(a: &mut App, wanted: Vec<(String, HICON)>) {
    let mut kept: Vec<TraySlot> = Vec::new();
    for (index, (tip, hicon)) in wanted.into_iter().enumerate() {
        let id = 1 + index as u32;
        let existing = a.tray.iter().find(|s| s.id == id).cloned();
        match existing {
            Some(old) => {
                if tray::update(a.hwnd, id, hicon, &tip) {
                    unsafe {
                        let _ = DestroyIcon(old.icon);
                    }
                    kept.push(TraySlot { id, icon: hicon });
                } else {
                    unsafe {
                        let _ = DestroyIcon(hicon);
                    }
                    kept.push(old);
                }
            }
            None => {
                if tray::add(a.hwnd, id, hicon, &tip) {
                    kept.push(TraySlot { id, icon: hicon });
                } else {
                    unsafe {
                        let _ = DestroyIcon(hicon);
                    }
                }
            }
        }
    }

    let keep_ids: Vec<u32> = kept.iter().map(|s| s.id).collect();
    for old in a.tray.iter() {
        if !keep_ids.contains(&old.id) {
            tray::remove(a.hwnd, old.id);
            unsafe {
                let _ = DestroyIcon(old.icon);
            }
        }
    }
    a.tray = kept;
}

fn notify_low_battery(a: &mut App, visible: &[Device]) {
    if !a.cfg.low_battery_alert {
        return;
    }
    let Some(slot_id) = a.tray.first().map(|t| t.id) else {
        return;
    };
    for device in visible {
        let Some(percent) = device.percent else {
            continue;
        };
        if (percent as u32) <= a.cfg.low_battery_threshold && !device.charging {
            if a.alerted.insert(device.key.clone()) {
                tray::notify(
                    a.hwnd,
                    slot_id,
                    &format!("{} battery low", device.name),
                    &format!("{} is at {}%.", device.name, percent),
                );
            }
        } else {
            a.alerted.remove(&device.key);
        }
    }
}

const ID_SETTINGS: usize = 100;
const ID_REFRESH: usize = 101;
const ID_GLYPH: usize = 102;
const ID_NUMBER: usize = 103;
const ID_INDIVIDUAL: usize = 104;
const ID_AUTOSTART: usize = 105;
const ID_ABOUT: usize = 106;
const ID_EXIT: usize = 107;

fn append(menu: HMENU, flags: MENU_ITEM_FLAGS, id: usize, text: &str) {
    let text = wide(text);
    unsafe {
        let _ = AppendMenuW(menu, flags, id, PCWSTR(text.as_ptr()));
    }
}

pub fn popup_menu(a: &mut App) {
    unsafe {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };

        let visible: Vec<Device> = a
            .devices
            .iter()
            .filter(|d| d.kind.allowed(&a.cfg))
            .cloned()
            .collect();
        if visible.is_empty() {
            append(menu, MF_STRING | MF_GRAYED, 0, "No wireless devices found");
        } else {
            for device in visible.iter().take(6) {
                append(
                    menu,
                    MF_STRING | MF_GRAYED,
                    0,
                    &format!("{}  {}", device.name, icon::percent_text(device.percent)),
                );
            }
        }
        append(menu, MF_SEPARATOR, 0, "");
        append(menu, MF_STRING, ID_SETTINGS, "Settings…");
        append(menu, MF_STRING, ID_REFRESH, "Check again now");
        append(menu, MF_SEPARATOR, 0, "");

        let glyph_flags = if a.cfg.icon_style == IconStyle::Glyph {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        let number_flags = if a.cfg.icon_style == IconStyle::Number {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        append(menu, glyph_flags, ID_GLYPH, "Icon: device shape");
        append(menu, number_flags, ID_NUMBER, "Icon: battery number");

        let individual_flags = if a.cfg.individual_icons {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        append(menu, individual_flags, ID_INDIVIDUAL, "One icon per device");
        let autostart_flags = if autostart_enabled() {
            MF_STRING | MF_CHECKED
        } else {
            MF_STRING | MF_UNCHECKED
        };
        append(menu, autostart_flags, ID_AUTOSTART, "Start with Windows");
        append(menu, MF_SEPARATOR, 0, "");
        append(menu, MF_STRING, ID_ABOUT, "About…");
        append(menu, MF_STRING, ID_EXIT, "Exit");

        let mut point = POINT::default();
        if GetCursorPos(&mut point).is_err() {
            point = a.panel_pos;
        }
        let _ = SetForegroundWindow(a.hwnd);
        let command = TrackPopupMenuEx(
            menu,
            (TPM_RIGHTBUTTON | TPM_RETURNCMD | TPM_NONOTIFY).0,
            point.x,
            point.y,
            a.hwnd,
            None,
        );
        let _ = PostMessageW(a.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        let id = command.0 as usize;
        if id != 0 {
            command_id(a, id);
        }
    }
}

pub fn command(a: &mut App, id: usize) {
    command_id(a, id)
}

fn command_id(a: &mut App, id: usize) {
    match id {
        ID_SETTINGS => perform(a, Action::Settings),
        ID_REFRESH => refresh(a),
        ID_GLYPH => {
            a.cfg.icon_style = IconStyle::Glyph;
            let _ = a.cfg.save();
            sync(a);
        }
        ID_NUMBER => {
            a.cfg.icon_style = IconStyle::Number;
            let _ = a.cfg.save();
            sync(a);
        }
        ID_INDIVIDUAL => {
            a.cfg.individual_icons = !a.cfg.individual_icons;
            let _ = a.cfg.save();
            sync(a);
        }
        ID_AUTOSTART => {
            let enabled = autostart_enabled();
            let _ = set_autostart(!enabled);
        }
        ID_ABOUT => {
            let message = about_text();
            let text = wide(&message);
            let caption = wide("About");
            let _ = unsafe {
                MessageBoxW(
                    a.hwnd,
                    PCWSTR(text.as_ptr()),
                    PCWSTR(caption.as_ptr()),
                    MB_OK | MB_ICONINFORMATION,
                )
            };
        }
        ID_EXIT => quit(a),
        _ => {}
    }
}

fn run_value() -> Option<Vec<u16>> {
    unsafe {
        let sub = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let name = wide("WirelessBatteryMonitor");
        let mut size = 0u32;
        let mut kind = REG_VALUE_TYPE::default();
        let rc = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            Some(&mut kind),
            None,
            Some(&mut size),
        );
        if rc.is_err() || size == 0 || size > 4096 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        let rc = RegGetValueW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            PCWSTR(name.as_ptr()),
            RRF_RT_REG_SZ,
            Some(&mut kind),
            Some(buf.as_mut_ptr() as *mut c_void),
            Some(&mut size),
        );
        if rc.is_err() {
            return None;
        }
        Some(buf)
    }
}

pub fn autostart_enabled() -> bool {
    run_value().is_some()
}

pub fn set_autostart(enabled: bool) -> bool {
    unsafe {
        let sub = wide("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
        let mut key = HKEY::default();
        let mut disposition = REG_OPEN_CREATE_OPTIONS(0);
        let _ = &mut disposition;
        let rc = RegCreateKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(sub.as_ptr()),
            0,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE | KEY_QUERY_VALUE,
            None,
            &mut key,
            None,
        );
        if rc.is_err() {
            return false;
        }
        let name = wide("WirelessBatteryMonitor");
        let result = if enabled {
            let exe = match std::env::current_exe() {
                Ok(path) => path,
                Err(_) => {
                    let _ = RegCloseKey(key);
                    return false;
                }
            };
            let quoted = format!("\"{}\"", exe.display());
            let value = wide(&quoted);
            let bytes = std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2);
            RegSetValueExW(key, PCWSTR(name.as_ptr()), 0, REG_SZ, Some(bytes)).is_ok()
        } else {
            RegDeleteValueW(key, PCWSTR(name.as_ptr())).is_ok()
        };
        let _ = RegCloseKey(key);
        result
    }
}

pub fn on_scan_done(a: &mut App) {
    if take_results(a) {
        sync(a);
        if a.panel_visible {
            panel::render(a);
        }
    }
}

pub fn on_timer(a: &mut App) {
    // Watchdog: a scan that never returns would otherwise stop all polling.
    if a.shared.busy.load(Ordering::SeqCst) {
        let elapsed = a
            .shared
            .started
            .lock()
            .map(|s| s.elapsed())
            .unwrap_or_default();
        if elapsed > WATCHDOG {
            a.shared.busy.store(false, Ordering::SeqCst);
        } else {
            return;
        }
    }
    spawn_scan(a);
}

pub fn on_tray_message(a: &mut App, message: u32) {
    match message {
        WM_LBUTTONUP | WM_LBUTTONDBLCLK => panel::toggle(a),
        WM_RBUTTONUP | WM_CONTEXTMENU => popup_menu(a),
        _ => {}
    }
}

pub fn restart_timer(a: &App) {
    let interval = a.cfg.poll_seconds.max(5) * 1000;
    unsafe {
        let _ = KillTimer(a.hwnd, 1);
        SetTimer(a.hwnd, 1, interval, None);
    }
}

pub fn about_text() -> String {
    format!(
        "Wireless Battery Monitor {}\n\nA lightweight tray app that reports battery levels for wireless mice, keyboards and headphones.\n\nhttps://github.com/Sensei002/wireless-battery-monitor",
        env!("CARGO_PKG_VERSION")
    )
}

//! Wireless Battery Monitor — a tiny tray app that reports battery levels of
//! wireless mice, keyboards and headphones on Windows.

#![windows_subsystem = "windows"]
// Win32 struct initialisation is done field-by-field (the structs are huge), and
// GDI+ helpers legitimately take many coordinates.
#![allow(clippy::field_reassign_with_default)]
#![allow(clippy::too_many_arguments)]

mod app;
mod config;
mod devices;
mod gp;
mod icon;
mod panel;
mod settings;
mod theme;
mod tray;
mod util;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    GetDpiForSystem, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::App;
use crate::config::Config;

const CLASS: PCWSTR = w!("WbmHost");
const TIMER_SCAN: usize = 1;
const MUTEX_NAME: PCWSTR = w!("Local\\WirelessBatteryMonitor.SingleInstance");

fn main() {
    if std::env::args().any(|arg| arg == "--dump") {
        dump_report();
        return;
    }

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    if !acquire_single_instance() {
        // Another copy is already running: ask it to show its panel.
        unsafe {
            if let Ok(hwnd) = FindWindowW(CLASS, PCWSTR::null()) {
                let _ = PostMessageW(hwnd, tray::WM_SHOW_PANEL, WPARAM(0), LPARAM(0));
            }
        }
        return;
    }

    let token = gp::startup();
    theme::apply_dark_app_mode();

    let cfg = Config::load();
    let scale = unsafe { theme::scale_for(GetDpiForSystem()) };

    let hinst: HINSTANCE = unsafe { GetModuleHandleW(None).unwrap_or_default() }.into();
    if !register(hinst) {
        gp::shutdown(token);
        return;
    }
    panel::register(hinst);
    settings::register(hinst);

    let shared = app::share();
    let hwnd = match create_host(hinst) {
        Some(hwnd) => hwnd,
        None => {
            gp::shutdown(token);
            return;
        }
    };
    let pnl = panel::create(hinst);

    app::install(App {
        hwnd,
        panel: pnl,
        cfg,
        scale,
        devices: Vec::new(),
        tray: Vec::new(),
        panel_visible: false,
        panel_pos: POINT::default(),
        panel_hits: Vec::new(),
        hover: None,
        shared,
        scanned_once: false,
        alerted: std::collections::HashSet::new(),
        quit: false,
    });

    let a = app::app();
    app::restart_timer(a);
    app::refresh(a);
    app::sync(a);

    message_loop();

    gp::shutdown(token);
}

fn acquire_single_instance() -> bool {
    unsafe {
        let handle = CreateMutexW(None, BOOL(1), MUTEX_NAME);
        match handle {
            Ok(handle) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    let _ = CloseHandle(handle);
                    return false;
                }
                let _ = handle; // handle stays open for the process lifetime
                true
            }
            Err(_) => true,
        }
    }
}

fn register(hinst: HINSTANCE) -> bool {
    unsafe {
        let mut wc = WNDCLASSEXW::default();
        wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
        wc.lpfnWndProc = Some(host_proc);
        wc.hInstance = hinst;
        wc.lpszClassName = CLASS;
        if RegisterClassExW(&wc) != 0 {
            return true;
        }
        GetLastError() == ERROR_CLASS_ALREADY_EXISTS
    }
}

fn create_host(hinst: HINSTANCE) -> Option<HWND> {
    unsafe {
        CreateWindowExW(
            WS_EX_TOOLWINDOW,
            CLASS,
            w!("Wireless Battery Monitor"),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            hinst,
            None,
        )
        .ok()
    }
}

fn message_loop() {
    unsafe {
        let mut msg = MSG::default();
        loop {
            let result = GetMessageW(&mut msg, None, 0, 0);
            if result.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            let _ = DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn host_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        tray::WM_TRAY => {
            let a = app::app();
            let message = (lparam.0 & 0xFFFF) as u32;
            app::on_tray_message(a, message);
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            app::command(app::app(), id);
            LRESULT(0)
        }
        tray::WM_SHOW_PANEL => {
            panel::toggle(app::app());
            LRESULT(0)
        }
        tray::WM_SCAN_DONE => {
            let a = app::app();
            app::on_scan_done(a);
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_SCAN {
                app::on_timer(app::app());
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
/// Diagnostic mode: scan once and write what was found to %TEMP%\wbm-dump.txt.
fn dump_report() {
    let cfg = Config::load();
    let devices = devices::scan();
    let mut text = String::new();
    text.push_str(&format!("poll_seconds={}\n", cfg.poll_seconds));
    text.push_str(&format!("icon_style={}\n", cfg.icon_style.key()));
    text.push_str(&format!("devices={}\n\n", devices.len()));
    for d in &devices {
        text.push_str(&format!(
            "- name={:?}\n  kind={:?} transport={:?} percent={:?} charging={} source={:?} allowed={}\n",
            d.name,
            d.kind,
            d.transport,
            d.percent,
            d.charging,
            d.source,
            d.kind.allowed(&cfg),
        ));
    }
    if devices.is_empty() {
        text.push_str("(no wireless devices found)\n");
    }

    let mut probes: Vec<String> = Vec::new();
    let hid = devices::hidwin::interfaces();
    probes.push(format!("hidwin interfaces: {}", hid.len()));
    for info in hid.iter().take(12) {
        probes.push(format!(
            "  vid={:04X} pid={:04X} up={:04X} u={:04X} hidpp={} product={:?}",
            info.vid,
            info.pid,
            info.usage_page,
            info.usage,
            info.is_hidpp(),
            info.product
        ));
    }
    let mut tmp = Vec::new();
    devices::cfgmgr::scan(&mut tmp);
    probes.push(format!("cfgmgr: {}", tmp.len()));
    let mut tmp = Vec::new();
    devices::hidpp::scan(&mut tmp);
    probes.push(format!("hidpp: {}", tmp.len()));
    let mut tmp = Vec::new();
    devices::hidbat::scan(&mut tmp);
    probes.push(format!("hidbat: {}", tmp.len()));
    let mut tmp = Vec::new();
    devices::atk::scan(&mut tmp);
    probes.push(format!("atk: {}", tmp.len()));
    text.push_str(&probes.join("\n"));
    let path = std::env::temp_dir().join("wbm-dump.txt");
    match std::fs::write(&path, text) {
        Ok(()) => {}
        Err(err) => {
            let _ = std::fs::write(
                std::env::current_dir()
                    .unwrap_or_default()
                    .join("wbm-dump.txt"),
                format!("could not write {}: {}", path.display(), err),
            );
        }
    }
}

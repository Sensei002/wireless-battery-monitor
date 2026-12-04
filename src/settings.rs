//! The settings window (plain Win32 controls, no extra crates).

use std::ffi::c_void;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForSystem};
use windows::Win32::UI::Input::KeyboardAndMouse::VK_ESCAPE;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{self, App};
use crate::config::IconStyle;
use crate::theme;
use crate::util::wide;

pub const CLASS: PCWSTR = w!("WbmSettings");

const ID_STYLE: usize = 1001;
const ID_INDIVIDUAL: usize = 1002;
const ID_MOUSE: usize = 1003;
const ID_KEYBOARD: usize = 1004;
const ID_AUDIO: usize = 1005;
const ID_OTHER: usize = 1006;
const ID_POLL: usize = 1007;
const ID_ALERT: usize = 1008;
const ID_THRESHOLD: usize = 1009;
const ID_AUTOSTART: usize = 1010;
const ID_CHECKNOW: usize = 1011;
const ID_OK: usize = 1;
const ID_CANCEL: usize = 2;

const POLL_CHOICES: [u32; 6] = [10, 30, 60, 120, 300, 900];
const POLL_LABELS: [&str; 6] = [
    "10 seconds",
    "30 seconds",
    "1 minute",
    "2 minutes",
    "5 minutes",
    "15 minutes",
];
const THRESHOLD_CHOICES: [u32; 6] = [5, 10, 15, 20, 25, 30];
const THRESHOLD_LABELS: [&str; 6] = ["5%", "10%", "15%", "20%", "25%", "30%"];

const CHILD_VISIBLE: u32 = WS_CHILD.0 | WS_VISIBLE.0;

const CLIENT_W: f32 = 480.0;
const CLIENT_H: f32 = 452.0;

struct Controls {
    hwnd: HWND,
    style: HWND,
    individual: HWND,
    mouse: HWND,
    keyboard: HWND,
    audio: HWND,
    other: HWND,
    poll: HWND,
    alert: HWND,
    threshold: HWND,
    autostart: HWND,
    font: HFONT,
    bg: HBRUSH,
}

static mut WINDOW: Option<Controls> = None;

fn controls() -> &'static mut Option<Controls> {
    unsafe { &mut *std::ptr::addr_of_mut!(WINDOW) }
}

fn class(hinst: HINSTANCE) -> WNDCLASSEXW {
    let mut wc = WNDCLASSEXW::default();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.style = CS_HREDRAW | CS_VREDRAW;
    wc.lpfnWndProc = Some(wndproc);
    wc.hInstance = hinst;
    wc.hCursor = unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() };
    wc.hbrBackground = unsafe { CreateSolidBrush(COLORREF(theme::to_colorref(settings_bg()))) };
    wc.lpszClassName = CLASS;
    wc
}

pub fn register(hinst: HINSTANCE) -> bool {
    unsafe {
        if RegisterClassExW(&class(hinst)) != 0 {
            return true;
        }
        GetLastError() == ERROR_CLASS_ALREADY_EXISTS
    }
}

fn settings_bg() -> u32 {
    if theme::app_uses_light_theme() {
        0xFFF7F7F9
    } else {
        theme::BG
    }
}

fn settings_fg() -> u32 {
    if theme::app_uses_light_theme() {
        0xFF1A1A1A
    } else {
        theme::TEXT
    }
}

pub fn open(_a: &mut App) {
    unsafe {
        if let Some(state) = controls() {
            let _ = ShowWindow(state.hwnd, SW_SHOW);
            let _ = SetForegroundWindow(state.hwnd);
            return;
        }

        let hinst = app::instance_handle();
        let dpi = GetDpiForSystem();
        let scale = theme::scale_for(dpi);
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: theme::dip(CLIENT_W, scale),
            bottom: theme::dip(CLIENT_H, scale),
        };
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let ex = WS_EX_DLGMODALFRAME;
        let _ = AdjustWindowRectExForDpi(&mut rect, style, false, ex, dpi);
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let screen_w = GetSystemMetrics(SM_CXSCREEN);
        let screen_h = GetSystemMetrics(SM_CYSCREEN);
        let x = ((screen_w - width) / 2).max(0);
        let y = ((screen_h - height) / 2).max(0);

        let title = wide("Wireless Battery Monitor — Settings");
        if let Ok(hwnd) = CreateWindowExW(
            ex,
            CLASS,
            PCWSTR(title.as_ptr()),
            style,
            x,
            y,
            width,
            height,
            None,
            None,
            hinst,
            None,
        ) {
            let _ = ShowWindow(hwnd, SW_SHOW);
            let _ = SetForegroundWindow(hwnd);
        }
    }
}

unsafe fn child(
    parent: HWND,
    class_name: PCWSTR,
    text: &str,
    style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    hinst: HINSTANCE,
    font: HFONT,
) -> HWND {
    let text = wide(text);
    let hwnd = CreateWindowExW(
        WINDOW_EX_STYLE(0),
        class_name,
        PCWSTR(text.as_ptr()),
        WINDOW_STYLE(style),
        x,
        y,
        w,
        h,
        parent,
        HMENU(id as *mut c_void),
        hinst,
        None,
    )
    .unwrap_or_default();
    if !hwnd.0.is_null() && !font.0.is_null() {
        SendMessageW(hwnd, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
    }
    hwnd
}

unsafe fn set_checked(hwnd: HWND, value: bool) {
    let state = if value {
        BST_CHECKED.0 as usize
    } else {
        BST_UNCHECKED.0 as usize
    };
    SendMessageW(hwnd, BM_SETCHECK, WPARAM(state), LPARAM(0));
}

unsafe fn checked(hwnd: HWND) -> bool {
    SendMessageW(hwnd, BM_GETCHECK, WPARAM(0), LPARAM(0)).0 == BST_CHECKED.0 as isize
}

unsafe fn combo_index(hwnd: HWND) -> usize {
    let index = SendMessageW(hwnd, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
    if index < 0 {
        0
    } else {
        index as usize
    }
}

unsafe fn fill_combo(hwnd: HWND, labels: &[&str], selected: usize) {
    for label in labels {
        let text = wide(label);
        SendMessageW(
            hwnd,
            CB_ADDSTRING,
            WPARAM(0),
            LPARAM(text.as_ptr() as isize),
        );
    }
    SendMessageW(hwnd, CB_SETCURSEL, WPARAM(selected), LPARAM(0));
}

unsafe fn build(hwnd: HWND, hinst: HINSTANCE) {
    let a = app::app();
    let dpi = GetDpiForSystem();
    let s = theme::scale_for(dpi);
    let d = |value: f32| theme::dip(value, s);
    theme::allow_dark(hwnd);

    let mut lf = LOGFONTW::default();
    lf.lfHeight = -d(13.0);
    lf.lfWeight = FW_NORMAL.0 as i32;
    lf.lfCharSet = DEFAULT_CHARSET;
    let face: Vec<u16> = theme::FONT.encode_utf16().take(31).collect();
    lf.lfFaceName[..face.len()].copy_from_slice(&face);
    let font = CreateFontIndirectW(&lf);

    let bg = CreateSolidBrush(COLORREF(theme::to_colorref(settings_bg())));

    let label = |text: &str, x: f32, y: f32, w: f32, h: f32| {
        child(
            hwnd,
            w!("STATIC"),
            text,
            CHILD_VISIBLE, // SS_LEFT == 0
            d(x),
            d(y),
            d(w),
            d(h),
            0,
            hinst,
            font,
        )
    };

    label("Appearance", 16.0, 12.0, 200.0, 20.0);
    label("Tray icon style", 28.0, 44.0, 180.0, 22.0);
    label("Show level for", 28.0, 156.0, 180.0, 22.0);
    label("Check batteries every", 28.0, 274.0, 200.0, 22.0);

    let style_box = child(
        hwnd,
        w!("COMBOBOX"),
        "",
        CHILD_VISIBLE | WS_TABSTOP.0 | CBS_DROPDOWNLIST as u32,
        d(196.0),
        d(40.0),
        d(230.0),
        d(200.0),
        ID_STYLE,
        hinst,
        font,
    );
    fill_combo(
        style_box,
        &[IconStyle::Glyph.label(), IconStyle::Number.label()],
        if a.cfg.icon_style == IconStyle::Number {
            1
        } else {
            0
        },
    );
    theme::allow_dark(style_box);

    let individual = child(
        hwnd,
        w!("BUTTON"),
        "Show a separate icon for each device",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
        d(28.0),
        d(78.0),
        d(400.0),
        d(24.0),
        ID_INDIVIDUAL,
        hinst,
        font,
    );
    set_checked(individual, a.cfg.individual_icons);

    let mouse = child(
        hwnd,
        w!("BUTTON"),
        "Mouse",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
        d(28.0),
        d(182.0),
        d(110.0),
        d(24.0),
        ID_MOUSE,
        hinst,
        font,
    );
    set_checked(mouse, a.cfg.show_mouse);
    let keyboard = child(
        hwnd,
        w!("BUTTON"),
        "Keyboard",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
        d(146.0),
        d(182.0),
        d(110.0),
        d(24.0),
        ID_KEYBOARD,
        hinst,
        font,
    );
    set_checked(keyboard, a.cfg.show_keyboard);
    let audio = child(
        hwnd,
        w!("BUTTON"),
        "Headphones",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
        d(266.0),
        d(182.0),
        d(130.0),
        d(24.0),
        ID_AUDIO,
        hinst,
        font,
    );
    set_checked(audio, a.cfg.show_audio);
    let other = child(
        hwnd,
        w!("BUTTON"),
        "Other wireless devices",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
        d(28.0),
        d(206.0),
        d(240.0),
        d(24.0),
        ID_OTHER,
        hinst,
        font,
    );
    set_checked(other, a.cfg.show_other);

    let poll_index = POLL_CHOICES
        .iter()
        .position(|v| *v == a.cfg.poll_seconds)
        .unwrap_or(2);
    let poll = child(
        hwnd,
        w!("COMBOBOX"),
        "",
        CHILD_VISIBLE | WS_TABSTOP.0 | CBS_DROPDOWNLIST as u32,
        d(236.0),
        d(270.0),
        d(190.0),
        d(200.0),
        ID_POLL,
        hinst,
        font,
    );
    fill_combo(poll, &POLL_LABELS, poll_index);
    theme::allow_dark(poll);

    let alert = child(
        hwnd,
        w!("BUTTON"),
        "Warn me when a device drops below",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
        d(28.0),
        d(310.0),
        d(290.0),
        d(24.0),
        ID_ALERT,
        hinst,
        font,
    );
    set_checked(alert, a.cfg.low_battery_alert);
    let threshold_index = THRESHOLD_CHOICES
        .iter()
        .position(|v| *v == a.cfg.low_battery_threshold)
        .unwrap_or(2);
    let threshold = child(
        hwnd,
        w!("COMBOBOX"),
        "",
        CHILD_VISIBLE | WS_TABSTOP.0 | CBS_DROPDOWNLIST as u32,
        d(322.0),
        d(306.0),
        d(90.0),
        d(200.0),
        ID_THRESHOLD,
        hinst,
        font,
    );
    fill_combo(threshold, &THRESHOLD_LABELS, threshold_index);
    theme::allow_dark(threshold);

    let autostart = child(
        hwnd,
        w!("BUTTON"),
        "Start with Windows",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_AUTOCHECKBOX as u32,
        d(28.0),
        d(374.0),
        d(240.0),
        d(24.0),
        ID_AUTOSTART,
        hinst,
        font,
    );
    set_checked(autostart, app::autostart_enabled());

    child(
        hwnd,
        w!("BUTTON"),
        "Check now",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
        d(16.0),
        d(410.0),
        d(110.0),
        d(30.0),
        ID_CHECKNOW,
        hinst,
        font,
    );
    child(
        hwnd,
        w!("BUTTON"),
        "OK",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
        d(258.0),
        d(410.0),
        d(100.0),
        d(30.0),
        ID_OK,
        hinst,
        font,
    );
    child(
        hwnd,
        w!("BUTTON"),
        "Cancel",
        CHILD_VISIBLE | WS_TABSTOP.0 | BS_PUSHBUTTON as u32,
        d(364.0),
        d(410.0),
        d(100.0),
        d(30.0),
        ID_CANCEL,
        hinst,
        font,
    );

    *controls() = Some(Controls {
        hwnd,
        style: style_box,
        individual,
        mouse,
        keyboard,
        audio,
        other,
        poll,
        alert,
        threshold,
        autostart,
        font,
        bg,
    });
}

unsafe fn close(hwnd: HWND) {
    if let Some(state) = controls().take() {
        let _ = DeleteObject(HGDIOBJ(state.font.0));
        let _ = DeleteObject(HGDIOBJ(state.bg.0));
    }
    let _ = DestroyWindow(hwnd);
}

unsafe fn commit(hwnd: HWND) {
    let a = app::app();
    let Some(state) = controls().as_ref() else {
        return;
    };
    let cfg_ptr = &mut a.cfg;
    cfg_ptr.icon_style = if combo_index(state.style) == 1 {
        IconStyle::Number
    } else {
        IconStyle::Glyph
    };
    cfg_ptr.individual_icons = checked(state.individual);
    cfg_ptr.show_mouse = checked(state.mouse);
    cfg_ptr.show_keyboard = checked(state.keyboard);
    cfg_ptr.show_audio = checked(state.audio);
    cfg_ptr.show_other = checked(state.other);
    cfg_ptr.poll_seconds = POLL_CHOICES
        .get(combo_index(state.poll))
        .copied()
        .unwrap_or(60);
    cfg_ptr.low_battery_alert = checked(state.alert);
    cfg_ptr.low_battery_threshold = THRESHOLD_CHOICES
        .get(combo_index(state.threshold))
        .copied()
        .unwrap_or(15);
    let want_autostart = checked(state.autostart);
    let _ = cfg_ptr.save();

    if want_autostart != app::autostart_enabled() {
        let _ = app::set_autostart(want_autostart);
    }

    app::restart_timer(a);
    app::sync(a);
    a.alerted.clear();
    close(hwnd);
}

pub unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CREATE => {
            build(hwnd, app::instance_handle());
            LRESULT(0)
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            if id == ID_OK {
                commit(hwnd);
            } else if id == ID_CANCEL {
                close(hwnd);
            } else if id == ID_CHECKNOW {
                app::refresh(app::app());
            }
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let hdc = HDC(wparam.0 as *mut c_void);
            let _ = SetTextColor(hdc, COLORREF(theme::to_colorref(settings_fg())));
            let _ = SetBkColor(hdc, COLORREF(theme::to_colorref(settings_bg())));
            let _ = SetBkMode(hdc, TRANSPARENT);
            match controls().as_ref() {
                Some(state) => LRESULT(state.bg.0 as isize),
                None => LRESULT(0),
            }
        }
        WM_CLOSE => {
            close(hwnd);
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                close(hwnd);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

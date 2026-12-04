//! Settings window: a dark card layout drawn with GDI+, no child controls.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::result::Result::Ok;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::UI::Controls::WM_MOUSELEAVE;
use windows::Win32::UI::HiDpi::GetDpiForSystem;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE, VK_RETURN,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{self, App};
use crate::config::IconStyle;
use crate::devices::DeviceKind;
use crate::gp;
use crate::icon;
use crate::theme;

pub const CLASS: PCWSTR = w!("WbmSettings");
const MENU_CLASS: PCWSTR = w!("WbmSettingsMenu");

const W: f32 = 500.0;
const H: f32 = 546.0;
const SHADOW: f32 = 20.0;

const SURFACE: u32 = 0xFF25272B;
const SURFACE_LINE: u32 = 0xFF33363B;
const SEG_BG: u32 = 0xFF1B1D20;
const SEG_ON: u32 = 0xFF33465E;
const SEG_HOVER: u32 = 0xFF292C31;
const FIELD_BG: u32 = 0xFF1D1F23;
const FIELD_BG_HOVER: u32 = 0xFF24272B;
const SWITCH_OFF: u32 = 0xFF3B3E44;
const SWITCH_OFF_HOVER: u32 = 0xFF4A4E55;
const TEXT_SOFT: u32 = 0xFFD3D6DA;
const BTN_DARK: u32 = 0xFF2A2D31;
const BTN_DARK_HOVER: u32 = 0xFF34383E;
const ACCENT_HOVER: u32 = 0xFF6FB0FF;
const ON_ACCENT: u32 = 0xFF0C1726;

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Field {
    Poll,
    Threshold,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Hit {
    Close,
    StyleGlyph,
    StyleNumber,
    Individual,
    Kind(DeviceKind),
    Poll,
    Threshold,
    Alert,
    Autostart,
    CheckNow,
    Cancel,
    Save,
}

#[derive(Clone, Copy)]
struct Pending {
    style: IconStyle,
    individual: bool,
    mouse: bool,
    keyboard: bool,
    audio: bool,
    other: bool,
    poll: u32,
    alert: bool,
    threshold: u32,
    autostart: bool,
}

struct State {
    hwnd: HWND,
    menu: HWND,
    pending: Pending,
    scale: f32,
    pos: POINT,
    hover: Option<Hit>,
    field: Option<Field>,
    menu_hover: Option<usize>,
    menu_pos: POINT,
    menu_w: i32,
    menu_h: i32,
    slider_swallow: bool,
    visible: bool,
}

static mut STATE: Option<State> = None;

fn state() -> &'static mut Option<State> {
    unsafe { &mut *std::ptr::addr_of_mut!(STATE) }
}

#[derive(Clone, Copy)]
struct Layout {
    w: i32,
    h: i32,
    close: RECT,
    seg: RECT,
    row_individual: RECT,
    tiles: [(DeviceKind, RECT); 4],
    poll: RECT,
    threshold: RECT,
    row_alert: RECT,
    row_autostart: RECT,
    check: RECT,
    cancel: RECT,
    save: RECT,
}

type Proc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

fn class(hinst: HINSTANCE, name: PCWSTR, proc: Proc) -> WNDCLASSEXW {
    let mut wc = WNDCLASSEXW::default();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.style = CS_HREDRAW | CS_VREDRAW;
    wc.lpfnWndProc = Some(proc);
    wc.hInstance = hinst;
    wc.hCursor = unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() };
    wc.lpszClassName = name;
    wc
}

pub fn register(hinst: HINSTANCE) -> bool {
    unsafe {
        let mut ok = true;
        let procs: [(PCWSTR, Proc); 2] = [(CLASS, wndproc), (MENU_CLASS, menu_proc)];
        for (name, proc) in procs {
            if RegisterClassExW(&class(hinst, name, proc)) == 0
                && GetLastError() != ERROR_CLASS_ALREADY_EXISTS
            {
                ok = false;
            }
        }
        ok
    }
}

fn rect(x: f32, y: f32, w: f32, h: f32, scale: f32) -> RECT {
    RECT {
        left: theme::dip(x, scale),
        top: theme::dip(y, scale),
        right: theme::dip(x + w, scale),
        bottom: theme::dip(y + h, scale),
    }
}

fn layout(scale: f32) -> Layout {
    let mut tiles = [(DeviceKind::Mouse, RECT::default()); 4];
    let kinds = [
        DeviceKind::Mouse,
        DeviceKind::Keyboard,
        DeviceKind::Headset,
        DeviceKind::Other,
    ];
    for (i, kind) in kinds.iter().enumerate() {
        let column = i % 2;
        let row = i / 2;
        let x = 28.0 + column as f32 * (218.0 + 8.0);
        let y = 212.0 + row as f32 * (40.0 + 8.0);
        tiles[i] = (*kind, rect(x, y, 218.0, 40.0, scale));
    }
    Layout {
        w: theme::dip(W, scale),
        h: theme::dip(H, scale),
        close: rect(W - 22.0 - 30.0, 14.0, 30.0, 30.0, scale),
        seg: rect(282.0, 95.0, 180.0, 30.0, scale),
        row_individual: rect(38.0, 134.0, 424.0, 48.0, scale),
        tiles,
        poll: rect(312.0, 337.0, 150.0, 34.0, scale),
        threshold: rect(334.0, 389.0, 78.0, 32.0, scale),
        row_alert: rect(38.0, 380.0, 424.0, 50.0, scale),
        row_autostart: rect(38.0, 430.0, 424.0, 50.0, scale),
        check: rect(22.0, 494.0, 112.0, 34.0, scale),
        cancel: rect(276.0, 494.0, 96.0, 34.0, scale),
        save: rect(382.0, 494.0, 96.0, 34.0, scale),
    }
}

fn inside(r: &RECT, x: i32, y: i32) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

fn hit_test(l: &Layout, x: i32, y: i32) -> Option<Hit> {
    if inside(&l.close, x, y) {
        return Some(Hit::Close);
    }
    if inside(&l.seg, x, y) {
        let mid = (l.seg.left + l.seg.right) / 2;
        return Some(if x < mid {
            Hit::StyleGlyph
        } else {
            Hit::StyleNumber
        });
    }
    for (kind, r) in l.tiles {
        if inside(&r, x, y) {
            return Some(Hit::Kind(kind));
        }
    }
    if inside(&l.poll, x, y) {
        return Some(Hit::Poll);
    }
    if inside(&l.threshold, x, y) {
        return Some(Hit::Threshold);
    }
    if inside(&l.row_alert, x, y) {
        return Some(Hit::Alert);
    }
    if inside(&l.row_individual, x, y) {
        return Some(Hit::Individual);
    }
    if inside(&l.row_autostart, x, y) {
        return Some(Hit::Autostart);
    }
    for (r, hit) in [
        (l.check, Hit::CheckNow),
        (l.cancel, Hit::Cancel),
        (l.save, Hit::Save),
    ] {
        if inside(&r, x, y) {
            return Some(hit);
        }
    }
    None
}

fn pending_from(a: &App) -> Pending {
    let poll = if POLL_CHOICES.contains(&a.cfg.poll_seconds) {
        a.cfg.poll_seconds
    } else {
        60
    };
    let threshold = if THRESHOLD_CHOICES.contains(&a.cfg.low_battery_threshold) {
        a.cfg.low_battery_threshold
    } else {
        15
    };
    Pending {
        style: a.cfg.icon_style,
        individual: a.cfg.individual_icons,
        mouse: a.cfg.show_mouse,
        keyboard: a.cfg.show_keyboard,
        audio: a.cfg.show_audio,
        other: a.cfg.show_other,
        poll,
        alert: a.cfg.low_battery_alert,
        threshold,
        autostart: app::autostart_enabled(),
    }
}

unsafe fn create_windows() -> bool {
    let hinst = app::instance_handle();
    let hwnd = match CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW,
        CLASS,
        w!(""),
        WS_POPUP,
        0,
        0,
        120,
        120,
        None,
        None,
        hinst,
        None,
    ) {
        Ok(hwnd) => hwnd,
        Err(_) => return false,
    };
    let menu = match CreateWindowExW(
        WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        MENU_CLASS,
        w!(""),
        WS_POPUP,
        0,
        0,
        120,
        120,
        None,
        None,
        hinst,
        None,
    ) {
        Ok(menu) => menu,
        Err(_) => {
            let _ = DestroyWindow(hwnd);
            return false;
        }
    };
    *state() = Some(State {
        hwnd,
        menu,
        pending: Pending {
            style: IconStyle::Glyph,
            individual: true,
            mouse: true,
            keyboard: true,
            audio: true,
            other: true,
            poll: 60,
            alert: true,
            threshold: 15,
            autostart: false,
        },
        scale: 1.0,
        pos: POINT::default(),
        hover: None,
        field: None,
        menu_hover: None,
        menu_pos: POINT::default(),
        menu_w: 0,
        menu_h: 0,
        slider_swallow: false,
        visible: false,
    });
    true
}

fn centered(l: &Layout, margin: i32) -> (i32, i32) {
    unsafe {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let work = if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            }
        };
        let total_w = l.w + margin * 2;
        let total_h = l.h + margin * 2;
        let max_x = (work.right - total_w).max(work.left);
        let max_y = (work.bottom - total_h).max(work.top);
        let x = (work.left + (work.right - work.left - total_w) / 2).clamp(work.left, max_x);
        let y = (work.top + (work.bottom - work.top - total_h) / 2).clamp(work.top, max_y);
        (x, y)
    }
}

pub fn open(a: &mut App) {
    unsafe {
        if state().is_none() && !create_windows() {
            return;
        }
        let Some(current) = state().as_ref() else {
            return;
        };
        if current.visible {
            let _ = SetForegroundWindow(current.hwnd);
            let _ = SetFocus(current.hwnd);
            return;
        }

        let scale = theme::scale_for(GetDpiForSystem());
        let pending = pending_from(a);
        let margin = theme::dip(SHADOW, scale);
        let l = layout(scale);
        let (x, y) = centered(&l, margin);
        let Some(st) = state().as_mut() else {
            return;
        };
        st.scale = scale;
        st.pending = pending;
        st.pos = POINT { x, y };
        st.hover = None;
        st.field = None;
        st.menu_hover = None;
        st.visible = true;
        render(st);
        let total_w = l.w + margin * 2;
        let total_h = l.h + margin * 2;
        let _ = ShowWindow(st.hwnd, SW_SHOW);
        let _ = SetWindowPos(st.hwnd, HWND_TOP, x, y, total_w, total_h, SWP_SHOWWINDOW);
        let _ = SetForegroundWindow(st.hwnd);
        let _ = SetFocus(st.hwnd);
    }
}

fn hide() {
    let Some(st) = state().as_mut() else {
        return;
    };
    close_menu(st);
    st.visible = false;
    st.hover = None;
    unsafe {
        let _ = ShowWindow(st.hwnd, SW_HIDE);
    }
}

fn repaint() {
    if let Some(st) = state().as_ref() {
        unsafe {
            render(st);
        }
    }
}

fn commit() {
    let a = app::app();
    let Some(st) = state().as_ref() else {
        return;
    };
    let p = st.pending;
    a.cfg.icon_style = p.style;
    a.cfg.individual_icons = p.individual;
    a.cfg.show_mouse = p.mouse;
    a.cfg.show_keyboard = p.keyboard;
    a.cfg.show_audio = p.audio;
    a.cfg.show_other = p.other;
    a.cfg.poll_seconds = p.poll;
    a.cfg.low_battery_alert = p.alert;
    a.cfg.low_battery_threshold = p.threshold;
    let _ = a.cfg.save();
    if p.autostart != app::autostart_enabled() {
        let _ = app::set_autostart(p.autostart);
    }
    app::restart_timer(a);
    app::sync(a);
    a.alerted.clear();
    hide();
}

unsafe fn present<F: FnOnce(*mut GpGraphics, f32, f32)>(
    hwnd: HWND,
    pos: POINT,
    cw: i32,
    ch: i32,
    margin: i32,
    paint: F,
) {
    let total_w = cw + margin * 2;
    let total_h = ch + margin * 2;
    if total_w <= 0 || total_h <= 0 {
        return;
    }
    let screen = GetDC(None);
    let mem = CreateCompatibleDC(screen);
    let mut info = BITMAPINFO::default();
    info.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
    info.bmiHeader.biWidth = total_w;
    info.bmiHeader.biHeight = -total_h;
    info.bmiHeader.biPlanes = 1;
    info.bmiHeader.biBitCount = 32;
    info.bmiHeader.biCompression = BI_RGB.0;
    let mut bits: *mut c_void = null_mut();
    let dib = match CreateDIBSection(screen, &info, DIB_RGB_COLORS, &mut bits, None, 0) {
        Ok(dib) if !bits.is_null() => dib,
        _ => {
            let _ = DeleteDC(mem);
            ReleaseDC(None, screen);
            return;
        }
    };
    let old = SelectObject(mem, HGDIOBJ(dib.0));
    std::ptr::write_bytes(bits as *mut u8, 0, (total_w * total_h * 4) as usize);
    let g = gp::from_hdc(mem);
    paint(g, margin as f32, margin as f32);
    gp::delete_graphics(g);

    let dst = pos;
    let size = SIZE {
        cx: total_w,
        cy: total_h,
    };
    let src = POINT { x: 0, y: 0 };
    let blend = BLENDFUNCTION {
        BlendOp: 0,
        BlendFlags: 0,
        SourceConstantAlpha: 255,
        AlphaFormat: 1,
    };
    let _ = UpdateLayeredWindow(
        hwnd,
        screen,
        Some(&dst),
        Some(&size),
        mem,
        Some(&src),
        COLORREF(0),
        Some(&blend),
        ULW_ALPHA,
    );
    let _ = SelectObject(mem, old);
    let _ = DeleteObject(HGDIOBJ(dib.0));
    let _ = DeleteDC(mem);
    ReleaseDC(None, screen);
}

unsafe fn render(st: &State) {
    if st.hwnd.0.is_null() {
        return;
    }
    let l = layout(st.scale);
    let margin = theme::dip(SHADOW, st.scale);
    present(st.hwnd, st.pos, l.w, l.h, margin, |g, ox, oy| {
        draw(st, &l, g, ox, oy);
    });
}

unsafe fn text_at(
    g: *mut GpGraphics,
    s: f32,
    txt: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size: f32,
    bold: bool,
    color: u32,
) {
    gp::text_aligned(
        g,
        txt,
        x,
        y,
        w,
        h,
        size * s,
        bold,
        color,
        StringAlignmentNear,
        StringAlignmentCenter,
    );
}

unsafe fn text_center(
    g: *mut GpGraphics,
    s: f32,
    txt: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size: f32,
    bold: bool,
    color: u32,
) {
    gp::text_aligned(
        g,
        txt,
        x,
        y,
        w,
        h,
        size * s,
        bold,
        color,
        StringAlignmentCenter,
        StringAlignmentCenter,
    );
}

unsafe fn card(g: *mut GpGraphics, s: f32, x: f32, y: f32, w: f32, h: f32) {
    let radius = 10.0 * s;
    gp::fill_round_rect(g, x, y, w, h, radius, SURFACE);
    gp::stroke_round_rect(
        g,
        x + 0.5,
        y + 0.5,
        w - 1.0,
        h - 1.0,
        radius,
        1.0,
        SURFACE_LINE,
    );
}

unsafe fn divider(g: *mut GpGraphics, x1: f32, x2: f32, y: f32) {
    gp::fill_rect(g, x1, y, x2 - x1, 1.0, gp::alpha(theme::BORDER, 0x88));
}

unsafe fn draw_switch(g: *mut GpGraphics, s: f32, r: RECT, on: bool, hovered: bool) {
    let x = r.left as f32;
    let y = r.top as f32;
    let w = (r.right - r.left) as f32;
    let h = (r.bottom - r.top) as f32;
    let track = if on {
        theme::ACCENT
    } else if hovered {
        SWITCH_OFF_HOVER
    } else {
        SWITCH_OFF
    };
    gp::fill_round_rect(g, x, y, w, h, h * 0.5, track);
    let knob = h - 4.0 * s;
    let kx = if on {
        x + w - 2.0 * s - knob
    } else {
        x + 2.0 * s
    };
    gp::fill_ellipse(
        g,
        kx + knob * 0.5,
        y + h * 0.5,
        knob * 0.5,
        knob * 0.5,
        0xFFFFFFFF,
    );
}

unsafe fn draw_checkbox(g: *mut GpGraphics, s: f32, x: f32, y: f32, on: bool, hovered: bool) {
    let size = 18.0 * s;
    let radius = 5.0 * s;
    let line = if hovered {
        theme::TEXT_MUTED
    } else {
        0xFF4A4E55
    };
    if on {
        gp::fill_round_rect(g, x, y, size, size, radius, theme::ACCENT);
        gp::stroke_line(
            g,
            x + size * 0.26,
            y + size * 0.52,
            x + size * 0.44,
            y + size * 0.70,
            1.8 * s,
            0xFFFFFFFF,
        );
        gp::stroke_line(
            g,
            x + size * 0.44,
            y + size * 0.70,
            x + size * 0.75,
            y + size * 0.32,
            1.8 * s,
            0xFFFFFFFF,
        );
    } else {
        gp::fill_round_rect(g, x, y, size, size, radius, FIELD_BG);
        gp::stroke_round_rect(
            g,
            x + 0.5,
            y + 0.5,
            size - 1.0,
            size - 1.0,
            radius,
            1.0 * s,
            line,
        );
    }
}

unsafe fn draw_chevron(g: *mut GpGraphics, s: f32, cx: f32, cy: f32, color: u32) {
    gp::stroke_line(
        g,
        cx - 3.6 * s,
        cy - 1.4 * s,
        cx,
        cy + 2.2 * s,
        1.5 * s,
        color,
    );
    gp::stroke_line(
        g,
        cx,
        cy + 2.2 * s,
        cx + 3.6 * s,
        cy - 1.4 * s,
        1.5 * s,
        color,
    );
}

unsafe fn draw_check(g: *mut GpGraphics, s: f32, cx: f32, cy: f32, color: u32) {
    gp::stroke_line(
        g,
        cx - 3.2 * s,
        cy + 0.2 * s,
        cx - 0.6 * s,
        cy + 2.8 * s,
        1.9 * s,
        color,
    );
    gp::stroke_line(
        g,
        cx - 0.6 * s,
        cy + 2.8 * s,
        cx + 3.6 * s,
        cy - 2.6 * s,
        1.9 * s,
        color,
    );
}

unsafe fn draw_field(g: *mut GpGraphics, s: f32, r: &RECT, label: &str, hovered: bool, open: bool) {
    let x = r.left as f32;
    let y = r.top as f32;
    let w = (r.right - r.left) as f32;
    let h = (r.bottom - r.top) as f32;
    let bg = if hovered || open {
        FIELD_BG_HOVER
    } else {
        FIELD_BG
    };
    gp::fill_round_rect(g, x, y, w, h, 8.0 * s, bg);
    let border = if hovered || open {
        gp::alpha(theme::TEXT_MUTED, 0x88)
    } else {
        SURFACE_LINE
    };
    gp::stroke_round_rect(g, x + 0.5, y + 0.5, w - 1.0, h - 1.0, 8.0 * s, 1.0, border);
    text_at(
        g,
        s,
        label,
        x + 11.0 * s,
        y,
        w - 34.0 * s,
        h,
        12.0,
        false,
        TEXT_SOFT,
    );
    draw_chevron(g, s, x + w - 14.0 * s, y + h * 0.5, theme::TEXT_MUTED);
}

unsafe fn draw_button(g: *mut GpGraphics, s: f32, r: &RECT, label: &str, kind: u8, hovered: bool) {
    let x = r.left as f32;
    let y = r.top as f32;
    let w = (r.right - r.left) as f32;
    let h = (r.bottom - r.top) as f32;
    match kind {
        0 => {
            gp::fill_round_rect(
                g,
                x,
                y,
                w,
                h,
                8.0 * s,
                if hovered { ACCENT_HOVER } else { theme::ACCENT },
            );
            text_center(g, s, label, x, y, w, h, 12.5, true, ON_ACCENT);
        }
        1 => {
            if hovered {
                gp::fill_round_rect(g, x, y, w, h, 8.0 * s, BTN_DARK);
            } else {
                gp::stroke_round_rect(
                    g,
                    x + 0.5,
                    y + 0.5,
                    w - 1.0,
                    h - 1.0,
                    8.0 * s,
                    1.0,
                    SURFACE_LINE,
                );
            }
            text_center(
                g,
                s,
                label,
                x,
                y,
                w,
                h,
                12.5,
                false,
                if hovered {
                    theme::TEXT
                } else {
                    theme::TEXT_MUTED
                },
            );
        }
        _ => {
            gp::fill_round_rect(
                g,
                x,
                y,
                w,
                h,
                8.0 * s,
                if hovered { BTN_DARK_HOVER } else { BTN_DARK },
            );
            text_center(g, s, label, x, y, w, h, 12.5, false, theme::TEXT);
        }
    }
}

unsafe fn draw(st: &State, l: &Layout, g: *mut GpGraphics, ox: f32, oy: f32) {
    if g.is_null() {
        return;
    }
    let s = st.scale;
    let x = ox;
    let y = oy;
    let w = l.w as f32;
    let h = l.h as f32;
    let radius = 12.0 * s;

    for step in (0..6).rev() {
        let grow = (step as f32 + 1.0) * s * 1.3;
        gp::fill_round_rect(
            g,
            x - grow,
            y - grow + 3.0 * s,
            w + grow * 2.0,
            h + grow * 2.0,
            radius + grow,
            gp::alpha(0x0000_0000, 11),
        );
    }
    gp::fill_round_rect(g, x, y, w, h, radius, theme::BG);
    gp::stroke_round_rect(
        g,
        x + 0.5,
        y + 0.5,
        w - 1.0,
        h - 1.0,
        radius,
        1.0,
        gp::alpha(theme::BORDER, 0xDD),
    );

    text_at(
        g,
        s,
        "Settings",
        x + 22.0 * s,
        y + 10.0 * s,
        300.0 * s,
        28.0 * s,
        20.0,
        true,
        theme::TEXT,
    );
    text_at(
        g,
        s,
        "Wireless Battery Monitor",
        x + 22.0 * s,
        y + 39.0 * s,
        300.0 * s,
        16.0 * s,
        11.0,
        false,
        theme::TEXT_MUTED,
    );

    if st.hover == Some(Hit::Close) {
        gp::fill_round_rect(
            g,
            l.close.left as f32,
            l.close.top as f32,
            (l.close.right - l.close.left) as f32,
            (l.close.bottom - l.close.top) as f32,
            7.0 * s,
            theme::HOVER,
        );
    }
    let ccx = (l.close.left + l.close.right) as f32 * 0.5;
    let ccy = (l.close.top + l.close.bottom) as f32 * 0.5;
    let cross = 4.6 * s;
    let close_color = if st.hover == Some(Hit::Close) {
        theme::TEXT
    } else {
        theme::TEXT_MUTED
    };
    gp::stroke_line(
        g,
        ccx - cross,
        ccy - cross,
        ccx + cross,
        ccy + cross,
        1.5 * s,
        close_color,
    );
    gp::stroke_line(
        g,
        ccx - cross,
        ccy + cross,
        ccx + cross,
        ccy - cross,
        1.5 * s,
        close_color,
    );

    text_at(
        g,
        s,
        "APPEARANCE",
        x + 26.0 * s,
        y + 70.0 * s,
        200.0 * s,
        14.0 * s,
        10.0,
        true,
        theme::TEXT_MUTED,
    );
    card(g, s, x + 22.0 * s, y + 86.0 * s, 456.0 * s, 96.0 * s);
    divider(g, x + 38.0 * s, x + 462.0 * s, y + 134.0 * s);

    text_at(
        g,
        s,
        "Tray icon",
        x + 38.0 * s,
        y + 93.0 * s,
        230.0 * s,
        18.0 * s,
        13.5,
        true,
        theme::TEXT,
    );
    text_at(
        g,
        s,
        "Icon with percentage, or number only",
        x + 38.0 * s,
        y + 112.0 * s,
        230.0 * s,
        14.0 * s,
        10.5,
        false,
        theme::TEXT_MUTED,
    );

    let seg_x = l.seg.left as f32;
    let seg_y = l.seg.top as f32;
    let seg_w = (l.seg.right - l.seg.left) as f32;
    let seg_h = (l.seg.bottom - l.seg.top) as f32;
    gp::fill_round_rect(g, seg_x, seg_y, seg_w, seg_h, 8.0 * s, SEG_BG);
    let half = seg_w * 0.5;
    let selected = if st.pending.style == IconStyle::Glyph {
        0
    } else {
        1
    };
    for i in 0..2 {
        let hit = if i == 0 {
            Hit::StyleGlyph
        } else {
            Hit::StyleNumber
        };
        let rx = seg_x + i as f32 * half;
        if i as usize == selected {
            gp::fill_round_rect(
                g,
                rx + 2.0 * s,
                seg_y + 2.0 * s,
                half - 4.0 * s,
                seg_h - 4.0 * s,
                7.0 * s,
                SEG_ON,
            );
        } else if st.hover == Some(hit) {
            gp::fill_round_rect(
                g,
                rx + 2.0 * s,
                seg_y + 2.0 * s,
                half - 4.0 * s,
                seg_h - 4.0 * s,
                7.0 * s,
                SEG_HOVER,
            );
        }
        let label = if i == 0 { "Device + %" } else { "Number only" };
        let color = if i as usize == selected {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        };
        text_center(
            g,
            s,
            label,
            rx,
            seg_y,
            half,
            seg_h,
            11.5,
            i as usize == selected,
            color,
        );
    }

    if st.hover == Some(Hit::Individual) {
        gp::fill_round_rect(
            g,
            l.row_individual.left as f32 - 4.0 * s,
            l.row_individual.top as f32 + 2.0 * s,
            (l.row_individual.right - l.row_individual.left) as f32 + 8.0 * s,
            (l.row_individual.bottom - l.row_individual.top) as f32 - 4.0 * s,
            8.0 * s,
            gp::alpha(theme::HOVER, 0x99),
        );
    }
    text_at(
        g,
        s,
        "Separate icon for each device",
        x + 38.0 * s,
        y + 141.0 * s,
        360.0 * s,
        18.0 * s,
        13.5,
        true,
        theme::TEXT,
    );
    text_at(
        g,
        s,
        "One tray icon per device",
        x + 38.0 * s,
        y + 160.0 * s,
        360.0 * s,
        14.0 * s,
        10.0,
        false,
        theme::TEXT_MUTED,
    );
    let ind = RECT {
        left: theme::dip(424.0, s),
        top: theme::dip(147.0, s),
        right: theme::dip(462.0, s),
        bottom: theme::dip(169.0, s),
    };
    draw_switch(
        g,
        s,
        ind,
        st.pending.individual,
        st.hover == Some(Hit::Individual),
    );

    text_at(
        g,
        s,
        "SHOW LEVEL FOR",
        x + 26.0 * s,
        y + 192.0 * s,
        240.0 * s,
        14.0 * s,
        10.0,
        true,
        theme::TEXT_MUTED,
    );
    card(g, s, x + 22.0 * s, y + 206.0 * s, 456.0 * s, 100.0 * s);
    for (kind, r) in l.tiles {
        let hovered = st.hover == Some(Hit::Kind(kind));
        if hovered {
            gp::fill_round_rect(
                g,
                r.left as f32,
                r.top as f32,
                (r.right - r.left) as f32,
                (r.bottom - r.top) as f32,
                8.0 * s,
                theme::HOVER,
            );
        }
        let on = match kind {
            DeviceKind::Mouse => st.pending.mouse,
            DeviceKind::Keyboard => st.pending.keyboard,
            DeviceKind::Headset => st.pending.audio,
            DeviceKind::Other => st.pending.other,
        };
        icon::draw_glyph(
            g,
            kind,
            r.left as f32 + 12.0 * s,
            r.top as f32 + 12.0 * s,
            16.0 * s,
            16.0 * s,
            if on { theme::TEXT } else { theme::TEXT_MUTED },
        );
        text_at(
            g,
            s,
            kind.label(),
            r.left as f32 + 36.0 * s,
            r.top as f32,
            (r.right - r.left) as f32 - 78.0 * s,
            (r.bottom - r.top) as f32,
            12.5,
            false,
            if on { TEXT_SOFT } else { theme::TEXT_MUTED },
        );
        draw_checkbox(
            g,
            s,
            r.right as f32 - 30.0 * s,
            r.top as f32 + 11.0 * s,
            on,
            hovered,
        );
    }

    text_at(
        g,
        s,
        "BATTERY",
        x + 26.0 * s,
        y + 316.0 * s,
        240.0 * s,
        14.0 * s,
        10.0,
        true,
        theme::TEXT_MUTED,
    );
    card(g, s, x + 22.0 * s, y + 330.0 * s, 456.0 * s, 150.0 * s);
    divider(g, x + 38.0 * s, x + 462.0 * s, y + 380.0 * s);
    divider(g, x + 38.0 * s, x + 462.0 * s, y + 430.0 * s);

    text_at(
        g,
        s,
        "Check every",
        x + 38.0 * s,
        y + 337.0 * s,
        260.0 * s,
        18.0 * s,
        13.5,
        true,
        theme::TEXT,
    );
    text_at(
        g,
        s,
        "How often devices are polled",
        x + 38.0 * s,
        y + 356.0 * s,
        260.0 * s,
        14.0 * s,
        10.5,
        false,
        theme::TEXT_MUTED,
    );
    let poll_label = POLL_LABELS
        .get(
            POLL_CHOICES
                .iter()
                .position(|v| *v == st.pending.poll)
                .unwrap_or(2),
        )
        .copied()
        .unwrap_or("1 minute");
    draw_field(
        g,
        s,
        &l.poll,
        poll_label,
        st.hover == Some(Hit::Poll),
        st.field == Some(Field::Poll),
    );

    if st.hover == Some(Hit::Alert) {
        gp::fill_round_rect(
            g,
            l.row_alert.left as f32 - 4.0 * s,
            l.row_alert.top as f32 + 2.0 * s,
            (l.row_alert.right - l.row_alert.left) as f32 + 8.0 * s,
            (l.row_alert.bottom - l.row_alert.top) as f32 - 4.0 * s,
            8.0 * s,
            gp::alpha(theme::HOVER, 0x99),
        );
    }
    text_at(
        g,
        s,
        "Low battery alert",
        x + 38.0 * s,
        y + 387.0 * s,
        260.0 * s,
        18.0 * s,
        13.5,
        true,
        theme::TEXT,
    );
    text_at(
        g,
        s,
        "Notify when the level drops below",
        x + 38.0 * s,
        y + 406.0 * s,
        280.0 * s,
        14.0 * s,
        10.5,
        false,
        theme::TEXT_MUTED,
    );
    let threshold_label = THRESHOLD_LABELS
        .get(
            THRESHOLD_CHOICES
                .iter()
                .position(|v| *v == st.pending.threshold)
                .unwrap_or(2),
        )
        .copied()
        .unwrap_or("15%");
    draw_field(
        g,
        s,
        &l.threshold,
        threshold_label,
        st.hover == Some(Hit::Threshold),
        st.field == Some(Field::Threshold),
    );
    let alert = RECT {
        left: theme::dip(424.0, s),
        top: theme::dip(394.0, s),
        right: theme::dip(462.0, s),
        bottom: theme::dip(416.0, s),
    };
    draw_switch(g, s, alert, st.pending.alert, st.hover == Some(Hit::Alert));

    if st.hover == Some(Hit::Autostart) {
        gp::fill_round_rect(
            g,
            l.row_autostart.left as f32 - 4.0 * s,
            l.row_autostart.top as f32 + 2.0 * s,
            (l.row_autostart.right - l.row_autostart.left) as f32 + 8.0 * s,
            (l.row_autostart.bottom - l.row_autostart.top) as f32 - 4.0 * s,
            8.0 * s,
            gp::alpha(theme::HOVER, 0x99),
        );
    }
    text_at(
        g,
        s,
        "Start with Windows",
        x + 38.0 * s,
        y + 437.0 * s,
        360.0 * s,
        18.0 * s,
        13.5,
        true,
        theme::TEXT,
    );
    text_at(
        g,
        s,
        "Launch when you sign in",
        x + 38.0 * s,
        y + 456.0 * s,
        360.0 * s,
        14.0 * s,
        10.0,
        false,
        theme::TEXT_MUTED,
    );
    let auto = RECT {
        left: theme::dip(424.0, s),
        top: theme::dip(444.0, s),
        right: theme::dip(462.0, s),
        bottom: theme::dip(466.0, s),
    };
    draw_switch(
        g,
        s,
        auto,
        st.pending.autostart,
        st.hover == Some(Hit::Autostart),
    );

    draw_button(
        g,
        s,
        &l.check,
        "Check now",
        2,
        st.hover == Some(Hit::CheckNow),
    );
    draw_button(g, s, &l.cancel, "Cancel", 1, st.hover == Some(Hit::Cancel));
    draw_button(g, s, &l.save, "Save", 0, st.hover == Some(Hit::Save));
}

fn field_data(field: Field) -> (&'static [u32], &'static [&'static str]) {
    match field {
        Field::Poll => (&POLL_CHOICES, &POLL_LABELS),
        Field::Threshold => (&THRESHOLD_CHOICES, &THRESHOLD_LABELS),
    }
}

fn field_value(st: &State, field: Field) -> u32 {
    match field {
        Field::Poll => st.pending.poll,
        Field::Threshold => st.pending.threshold,
    }
}

unsafe fn render_menu(st: &State) {
    if st.menu.0.is_null() || st.menu_w <= 0 || st.menu_h <= 0 {
        return;
    }
    let margin = theme::dip(14.0, st.scale);
    present(
        st.menu,
        st.menu_pos,
        st.menu_w,
        st.menu_h,
        margin,
        |g, ox, oy| {
            draw_menu(st, g, ox, oy);
        },
    );
}

unsafe fn draw_menu(st: &State, g: *mut GpGraphics, ox: f32, oy: f32) {
    let Some(field) = st.field else {
        return;
    };
    if g.is_null() {
        return;
    }
    let s = st.scale;
    let w = st.menu_w as f32;
    let h = st.menu_h as f32;
    let radius = 10.0 * s;
    for step in (0..5).rev() {
        let grow = (step as f32 + 1.0) * s * 1.2;
        gp::fill_round_rect(
            g,
            ox - grow,
            oy - grow + 2.0 * s,
            w + grow * 2.0,
            h + grow * 2.0,
            radius + grow,
            gp::alpha(0x0000_0000, 12),
        );
    }
    gp::fill_round_rect(g, ox, oy, w, h, radius, 0xFF24262A);
    gp::stroke_round_rect(
        g,
        ox + 0.5,
        oy + 0.5,
        w - 1.0,
        h - 1.0,
        radius,
        1.0,
        SURFACE_LINE,
    );
    let pad = 6.0 * s;
    let item_h = 30.0 * s;
    let (values, labels) = field_data(field);
    let selected = values
        .iter()
        .position(|v| *v == field_value(st, field))
        .unwrap_or(0);
    for (i, label) in labels.iter().enumerate() {
        let top = oy + pad + i as f32 * item_h;
        let left = ox + pad;
        let right = ox + w - pad;
        if st.menu_hover == Some(i) {
            gp::fill_round_rect(
                g,
                left,
                top,
                right - left,
                item_h - 2.0 * s,
                6.0 * s,
                theme::HOVER,
            );
        }
        let color = if i == selected {
            theme::TEXT
        } else {
            TEXT_SOFT
        };
        text_at(
            g,
            s,
            label,
            left + 10.0 * s,
            top,
            right - left - 32.0 * s,
            item_h - 2.0 * s,
            12.0,
            i == selected,
            color,
        );
        if i == selected {
            draw_check(
                g,
                s,
                right - 14.0 * s,
                top + (item_h - 2.0 * s) * 0.5 - 1.0 * s,
                theme::ACCENT,
            );
        }
    }
}

fn close_menu(st: &mut State) {
    if st.field.take().is_some() {
        unsafe {
            let _ = ShowWindow(st.menu, SW_HIDE);
        }
        st.menu_hover = None;
    }
}

fn open_menu(field: Field) {
    let Some(st) = state().as_mut() else {
        return;
    };
    if st.field.is_some() {
        close_menu(st);
    }
    let l = layout(st.scale);
    let ctrl = match field {
        Field::Poll => l.poll,
        Field::Threshold => l.threshold,
    };
    let margin = theme::dip(14.0, st.scale);
    let settings_margin = theme::dip(SHADOW, st.scale);
    let item_h = theme::dip(30.0, st.scale);
    let pad = theme::dip(6.0, st.scale);
    let gap = theme::dip(6.0, st.scale);
    let menu_w = (ctrl.right - ctrl.left).max(theme::dip(132.0, st.scale));
    let items = field_data(field).1.len() as i32;
    let menu_h = pad * 2 + item_h * items;
    unsafe {
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromWindow(st.hwnd, MONITOR_DEFAULTTONEAREST);
        let work = if GetMonitorInfoW(monitor, &mut info).as_bool() {
            info.rcWork
        } else {
            RECT {
                left: 0,
                top: 0,
                right: GetSystemMetrics(SM_CXSCREEN),
                bottom: GetSystemMetrics(SM_CYSCREEN),
            }
        };
        let origin_x = st.pos.x + settings_margin;
        let origin_y = st.pos.y + settings_margin;
        let mut mx = origin_x + ctrl.left;
        let mut my = origin_y + ctrl.bottom + gap;
        if my + menu_h + margin > work.bottom {
            my = origin_y + ctrl.top - gap - menu_h;
        }
        let max_mx = (work.right - menu_w - margin).max(work.left);
        mx = mx.clamp(work.left + margin, max_mx.max(work.left + margin));
        my = my.max(work.top + margin);
        st.menu_pos = POINT {
            x: mx - margin,
            y: my - margin,
        };
        st.menu_w = menu_w;
        st.menu_h = menu_h;
        st.field = Some(field);
        st.menu_hover = None;
        render_menu(st);
        let _ = ShowWindow(st.menu, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            st.menu,
            HWND_TOPMOST,
            st.menu_pos.x,
            st.menu_pos.y,
            menu_w + margin * 2,
            menu_h + margin * 2,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

fn choose(index: usize) {
    let Some(st) = state().as_mut() else {
        return;
    };
    let Some(field) = st.field else {
        return;
    };
    let (values, _) = field_data(field);
    if let Some(value) = values.get(index).copied() {
        match field {
            Field::Poll => st.pending.poll = value,
            Field::Threshold => st.pending.threshold = value,
        }
    }
    close_menu(st);
    unsafe {
        render(st);
    }
}

fn click(hit: Hit) {
    match hit {
        Hit::Close | Hit::Cancel => hide(),
        Hit::Save => commit(),
        Hit::CheckNow => {
            let a = app::app();
            app::refresh(a);
        }
        Hit::StyleGlyph => {
            if let Some(st) = state().as_mut() {
                st.pending.style = IconStyle::Glyph;
            }
            repaint();
        }
        Hit::StyleNumber => {
            if let Some(st) = state().as_mut() {
                st.pending.style = IconStyle::Number;
            }
            repaint();
        }
        Hit::Individual => {
            if let Some(st) = state().as_mut() {
                st.pending.individual = !st.pending.individual;
            }
            repaint();
        }
        Hit::Kind(kind) => {
            if let Some(st) = state().as_mut() {
                match kind {
                    DeviceKind::Mouse => st.pending.mouse = !st.pending.mouse,
                    DeviceKind::Keyboard => st.pending.keyboard = !st.pending.keyboard,
                    DeviceKind::Headset => st.pending.audio = !st.pending.audio,
                    DeviceKind::Other => st.pending.other = !st.pending.other,
                }
            }
            repaint();
        }
        Hit::Alert => {
            if let Some(st) = state().as_mut() {
                st.pending.alert = !st.pending.alert;
            }
            repaint();
        }
        Hit::Autostart => {
            if let Some(st) = state().as_mut() {
                st.pending.autostart = !st.pending.autostart;
            }
            repaint();
        }
        Hit::Poll => open_menu(Field::Poll),
        Hit::Threshold => open_menu(Field::Threshold),
    }
}

unsafe fn track(hwnd: HWND) {
    let mut t = TRACKMOUSEEVENT {
        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    let _ = TrackMouseEvent(&mut t);
}

fn menu_index(st: &State, x: i32, y: i32) -> Option<usize> {
    st.field?;
    let pad = theme::dip(6.0, st.scale);
    let item_h = theme::dip(30.0, st.scale);
    if x < pad || x >= st.menu_w - pad || y < pad {
        return None;
    }
    let index = (y - pad) / item_h;
    let count = field_data(st.field.unwrap()).1.len() as i32;
    if index >= 0 && index < count {
        Some(index as usize)
    } else {
        None
    }
}

pub unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let Some(st) = state().as_mut() else {
                return LRESULT(0);
            };
            let margin = theme::dip(SHADOW, st.scale);
            let x = (lparam.0 & 0xFFFF) as i16 as i32 - margin;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - margin;
            let found = hit_test(&layout(st.scale), x, y);
            if found != st.hover {
                st.hover = found;
                render(st);
            }
            track(hwnd);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Some(st) = state().as_mut() {
                if st.hover.is_some() {
                    st.hover = None;
                    render(st);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if let Some(st) = state().as_mut() {
                if st.field.is_some() {
                    close_menu(st);
                    st.slider_swallow = true;
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let hit = {
                let Some(st) = state().as_mut() else {
                    return LRESULT(0);
                };
                if st.slider_swallow {
                    st.slider_swallow = false;
                    return LRESULT(0);
                }
                let margin = theme::dip(SHADOW, st.scale);
                let x = (lparam.0 & 0xFFFF) as i16 as i32 - margin;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - margin;
                hit_test(&layout(st.scale), x, y)
            };
            if let Some(hit) = hit {
                click(hit);
            }
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let scale = state().as_ref().map(|s| s.scale).unwrap_or(1.0);
            let margin = theme::dip(SHADOW, scale);
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = ScreenToClient(hwnd, &mut pt);
            let l = layout(scale);
            let header = theme::dip(64.0, scale);
            let in_header = pt.y - margin >= 0
                && pt.y - margin < header
                && !inside(&l.close, pt.x - margin, pt.y - margin);
            LRESULT(if in_header {
                HTCAPTION as isize
            } else {
                HTCLIENT as isize
            })
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                if let Some(st) = state().as_mut() {
                    if st.field.is_some() {
                        close_menu(st);
                        return LRESULT(0);
                    }
                }
                hide();
            } else if wparam.0 == VK_RETURN.0 as usize {
                commit();
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            hide();
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

unsafe extern "system" fn menu_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let Some(st) = state().as_mut() else {
                return LRESULT(0);
            };
            let margin = theme::dip(14.0, st.scale);
            let x = (lparam.0 & 0xFFFF) as i16 as i32 - margin;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - margin;
            let index = menu_index(st, x, y);
            if index != st.menu_hover {
                st.menu_hover = index;
                render_menu(st);
            }
            track(hwnd);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            if let Some(st) = state().as_mut() {
                if st.menu_hover.is_some() {
                    st.menu_hover = None;
                    render_menu(st);
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let Some(st) = state().as_ref() else {
                return LRESULT(0);
            };
            let margin = theme::dip(14.0, st.scale);
            let x = (lparam.0 & 0xFFFF) as i16 as i32 - margin;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - margin;
            let index = menu_index(st, x, y);
            if let Some(i) = index {
                choose(i);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if wparam.0 & 0xFFFF == WA_INACTIVE as usize {
                if let Some(st) = state().as_mut() {
                    close_menu(st);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                if let Some(st) = state().as_mut() {
                    close_menu(st);
                    let _ = SetFocus(st.hwnd);
                }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            if let Some(st) = state().as_mut() {
                close_menu(st);
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => LRESULT(0),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

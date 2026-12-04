//! The dark flyout panel that opens from the notification area.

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
    SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_ESCAPE,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::app::{app, Action, App, Hit};
use crate::devices::Device;
use crate::gp;
use crate::icon;
use crate::theme;
use crate::tray;

pub const CLASS: PCWSTR = w!("WbmPanel");

const PANEL_W: f32 = 344.0;
const HEADER_H: f32 = 40.0;
const ROW_H: f32 = 46.0;
const FOOTER_H: f32 = 40.0;
const PAD: f32 = 16.0;
const SHADOW: f32 = 20.0;

pub struct Layout {
    pub w: i32,
    pub h: i32,
    pub header_h: i32,
    pub row_h: i32,
    pub buttons: Vec<(usize, RECT, Action, &'static str)>,
}

pub fn register(hinst: HINSTANCE) -> bool {
    unsafe {
        if RegisterClassExW(&class(hinst, CLASS)) != 0 {
            return true;
        }
        GetLastError() == ERROR_CLASS_ALREADY_EXISTS
    }
}

pub fn class(hinst: HINSTANCE, name: PCWSTR) -> WNDCLASSEXW {
    let mut wc = WNDCLASSEXW::default();
    wc.cbSize = std::mem::size_of::<WNDCLASSEXW>() as u32;
    wc.style = CS_DROPSHADOW;
    wc.lpfnWndProc = Some(wndproc);
    wc.hInstance = hinst;
    wc.hCursor = unsafe { LoadCursorW(None, IDC_ARROW).unwrap_or_default() };
    wc.lpszClassName = name;
    wc
}

pub fn create(hinst: HINSTANCE) -> HWND {
    unsafe {
        let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_LAYERED;
        CreateWindowExW(
            ex,
            CLASS,
            w!(""),
            WS_POPUP,
            0,
            0,
            100,
            100,
            None,
            None,
            hinst,
            None,
        )
        .unwrap_or_default()
    }
}

pub fn toggle(a: &mut App) {
    if a.panel_visible {
        hide(a);
    } else {
        show(a);
    }
}

pub fn hide(a: &mut App) {
    unsafe {
        let _ = ShowWindow(a.panel, SW_HIDE);
    }
    a.panel_visible = false;
    a.hover = None;
}

pub fn show(a: &mut App) {
    // Opening the panel is the moment the user expects to see live values, so
    // start a scan right away instead of waiting for the next poll tick.
    crate::app::refresh(a);
    unsafe {
        a.scale = theme::scale_for(GetDpiForSystem());
        let (layout, hits) = compute_layout(a, a.scale);
        let margin = theme::dip(SHADOW, a.scale);

        let anchor = anchor_rect(a);
        let (x, y) = place(&layout, margin, anchor);
        a.panel_pos = POINT { x, y };
        a.panel_hits = hits;
        a.hover = None;
        a.panel_visible = true;

        render(a);
        let _ = ShowWindow(a.panel, SW_SHOWNOACTIVATE);
        let _ = SetWindowPos(
            a.panel,
            HWND_TOPMOST,
            x,
            y,
            layout.w + margin * 2,
            layout.h + margin * 2,
            SWP_NOACTIVATE,
        );
        let _ = SetForegroundWindow(a.panel);
        let _ = SetFocus(a.panel);
    }
}

fn anchor_rect(a: &App) -> RECT {
    if let Some(id) = a.tray.first().map(|t| t.id) {
        if let Some(rect) = tray::icon_rect(a.hwnd, id) {
            return rect;
        }
    }
    unsafe {
        let width = GetSystemMetrics(SM_CXSCREEN);
        let height = GetSystemMetrics(SM_CYSCREEN);
        RECT {
            left: width - 220,
            top: height - 48,
            right: width - 160,
            bottom: height - 16,
        }
    }
}

fn place(layout: &Layout, margin: i32, anchor: RECT) -> (i32, i32) {
    unsafe {
        let total_w = layout.w + margin * 2;
        let total_h = layout.h + margin * 2;
        let mut info = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let monitor = MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST);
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
        let mut x = anchor.left + (anchor.right - anchor.left) / 2 - total_w / 2;
        x = x.clamp(work.left, (work.right - total_w).max(work.left));
        let above = anchor.top > work.top + (work.bottom - work.top) / 2;
        let mut y = if above {
            anchor.top - total_h
        } else {
            anchor.bottom
        };
        y = y.clamp(work.top, (work.bottom - total_h).max(work.top));
        (x, y)
    }
}

fn compute_layout(a: &App, scale: f32) -> (Layout, Vec<Hit>) {
    let w = theme::dip(PANEL_W, scale);
    let header_h = theme::dip(HEADER_H, scale);
    let row_h = theme::dip(ROW_H, scale);
    let footer_h = theme::dip(FOOTER_H, scale);
    let body_h = if a.devices.is_empty() {
        theme::dip(104.0, scale)
    } else {
        row_h * a.devices.len() as i32
    };
    let h = header_h + body_h + footer_h;

    let button_w = theme::dip(62.0, scale);
    let button_h = theme::dip(26.0, scale);
    let gap = theme::dip(6.0, scale);
    let top = h - footer_h / 2 - button_h / 2;
    let mut right = w - theme::dip(PAD, scale);
    let mut hits = Vec::new();
    let mut buttons = Vec::new();
    for (label, action) in [
        ("Exit", Action::Exit),
        ("Refresh", Action::Refresh),
        ("Settings", Action::Settings),
    ] {
        let rect = RECT {
            left: right - button_w,
            top,
            right,
            bottom: top + button_h,
        };
        let index = hits.len();
        hits.push(Hit { rect, action });
        buttons.push((index, rect, action, label));
        right -= button_w + gap;
    }

    (
        Layout {
            w,
            h,
            header_h,
            row_h,
            buttons,
        },
        hits,
    )
}

pub fn render(a: &mut App) {
    if a.panel.0.is_null() {
        return;
    }
    unsafe {
        let margin = theme::dip(SHADOW, a.scale);
        let (layout, hits) = compute_layout(a, a.scale);
        a.panel_hits = hits;
        let total_w = layout.w + margin * 2;
        let total_h = layout.h + margin * 2;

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
        draw(a, g, &layout, margin as f32, a.scale);
        gp::delete_graphics(g);

        let dst = POINT {
            x: a.panel_pos.x,
            y: a.panel_pos.y,
        };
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
            a.panel,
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
        let _ = ReleaseDC(None, screen);
    }
}

unsafe fn draw(a: &App, g: *mut GpGraphics, layout: &Layout, m: f32, scale: f32) {
    if g.is_null() {
        return;
    }
    let x = m;
    let y = m;
    let w = layout.w as f32;
    let h = layout.h as f32;
    let radius = theme::dip(10.0, scale) as f32;

    for step in (0..6).rev() {
        let grow = (step as f32 + 1.0) * scale * 1.3;
        gp::fill_round_rect(
            g,
            x - grow,
            y - grow + 3.0 * scale,
            w + grow * 2.0,
            h + grow * 2.0,
            radius + grow,
            gp::alpha(0x0000_0000, 9),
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
        gp::alpha(theme::BORDER, 0xCC),
    );

    let pad = theme::dip(PAD, scale) as f32;
    let header_h = layout.header_h as f32;

    gp::text_aligned(
        g,
        "Wireless Battery Monitor",
        x + pad,
        y + header_h * 0.24,
        w - pad * 2.0,
        header_h * 0.52,
        theme::dip(11.0, scale) as f32,
        true,
        theme::TEXT_MUTED,
        StringAlignmentNear,
        StringAlignmentCenter,
    );
    if !a.devices.is_empty() {
        let count = format!("{} devices", a.devices.len());
        gp::text_aligned(
            g,
            &count,
            x + pad,
            y + header_h * 0.24,
            w - pad * 2.0,
            header_h * 0.52,
            theme::dip(10.5, scale) as f32,
            false,
            theme::TEXT_MUTED,
            StringAlignmentFar,
            StringAlignmentCenter,
        );
    }
    gp::fill_rect(
        g,
        x + pad,
        y + header_h - 0.5,
        w - pad * 2.0,
        1.0,
        gp::alpha(theme::BORDER, 0x80),
    );

    if a.devices.is_empty() {
        let cx = x + w * 0.5;
        icon::draw_glyph(
            g,
            crate::devices::DeviceKind::Other,
            cx - 14.0 * scale,
            y + header_h + 14.0 * scale,
            28.0 * scale,
            28.0 * scale,
            theme::TEXT_MUTED,
        );
        gp::text_aligned(
            g,
            "No wireless devices found",
            x,
            y + header_h + 50.0 * scale,
            w,
            18.0 * scale,
            theme::dip(12.0, scale) as f32,
            true,
            theme::TEXT,
            StringAlignmentCenter,
            StringAlignmentCenter,
        );
        gp::text_aligned(
            g,
            "Turn a device on, then press Refresh",
            x,
            y + header_h + 70.0 * scale,
            w,
            16.0 * scale,
            theme::dip(10.0, scale) as f32,
            false,
            theme::TEXT_MUTED,
            StringAlignmentCenter,
            StringAlignmentCenter,
        );
    } else {
        for (index, device) in a.devices.iter().enumerate() {
            let top = y + header_h + index as f32 * layout.row_h as f32;
            draw_row(g, device, x, top, w, layout.row_h as f32, pad, scale);
            if index + 1 < a.devices.len() {
                gp::fill_rect(
                    g,
                    x + pad,
                    top + layout.row_h as f32 - 0.5,
                    w - pad * 2.0,
                    1.0,
                    gp::alpha(theme::BORDER, 0x66),
                );
            }
        }
    }

    for (index, rect, action, label) in &layout.buttons {
        let hovered = a.hover == Some(*index);
        let rect = RECT {
            left: x as i32 + rect.left,
            top: y as i32 + rect.top,
            right: x as i32 + rect.right,
            bottom: y as i32 + rect.bottom,
        };
        let _ = action;
        if hovered {
            gp::fill_round_rect(
                g,
                rect.left as f32,
                rect.top as f32,
                (rect.right - rect.left) as f32,
                (rect.bottom - rect.top) as f32,
                theme::dip(6.0, scale) as f32,
                theme::HOVER,
            );
        }
        gp::text_centered(
            g,
            label,
            rect.left as f32,
            rect.top as f32,
            (rect.right - rect.left) as f32,
            (rect.bottom - rect.top) as f32,
            theme::dip(11.5, scale) as f32,
            hovered,
            if hovered {
                theme::TEXT
            } else {
                theme::TEXT_MUTED
            },
        );
    }
}

unsafe fn draw_row(
    g: *mut GpGraphics,
    device: &Device,
    x: f32,
    top: f32,
    w: f32,
    row_h: f32,
    pad: f32,
    scale: f32,
) {
    let glyph = 22.0 * scale;
    icon::draw_glyph(
        g,
        device.kind,
        x + pad,
        top + (row_h - glyph) * 0.5,
        glyph,
        glyph,
        theme::TEXT,
    );

    let text_x = x + pad + glyph + 12.0 * scale;
    let text_w = (w - (text_x - x) - pad - 78.0 * scale).max(40.0 * scale);
    gp::text_aligned(
        g,
        &device.name,
        text_x,
        top + 7.0 * scale,
        text_w,
        19.0 * scale,
        theme::dip(13.0, scale) as f32,
        true,
        theme::TEXT,
        StringAlignmentNear,
        StringAlignmentCenter,
    );

    let mut subtitle = format!("{} · {}", device.kind.label(), device.transport.label());
    if device.charging {
        subtitle.push_str(" · charging");
    }
    if device.percent.is_none() {
        subtitle.push_str(" · no report");
    }
    gp::text_aligned(
        g,
        &subtitle,
        text_x,
        top + 26.0 * scale,
        text_w,
        14.0 * scale,
        theme::dip(10.0, scale) as f32,
        false,
        theme::TEXT_MUTED,
        StringAlignmentNear,
        StringAlignmentCenter,
    );

    let color = match device.percent {
        Some(p) => theme::level_color(p, device.charging),
        None => theme::TEXT_MUTED,
    };
    gp::text_aligned(
        g,
        &icon::percent_text(device.percent),
        x + w - pad - 70.0 * scale,
        top + 9.0 * scale,
        70.0 * scale,
        28.0 * scale,
        theme::dip(17.0, scale) as f32,
        true,
        color,
        StringAlignmentFar,
        StringAlignmentCenter,
    );
}

fn hit_test(a: &App, x: i32, y: i32) -> Option<usize> {
    for (index, hit) in a.panel_hits.iter().enumerate() {
        if x >= hit.rect.left && x < hit.rect.right && y >= hit.rect.top && y < hit.rect.bottom {
            return Some(index);
        }
    }
    None
}

pub unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_MOUSEMOVE => {
            let a = app();
            let margin = theme::dip(SHADOW, a.scale);
            let x = (lparam.0 & 0xFFFF) as i16 as i32 - margin;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - margin;
            let found = hit_test(a, x, y);
            if found != a.hover {
                a.hover = found;
                render(a);
            }
            let mut track = TRACKMOUSEEVENT {
                cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: hwnd,
                dwHoverTime: 0,
            };
            let _ = TrackMouseEvent(&mut track);
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            let a = app();
            if a.hover.is_some() {
                a.hover = None;
                render(a);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let a = app();
            let margin = theme::dip(SHADOW, a.scale);
            let x = (lparam.0 & 0xFFFF) as i16 as i32 - margin;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 - margin;
            if let Some(index) = hit_test(a, x, y) {
                if let Some(hit) = a.panel_hits.get(index).copied() {
                    crate::app::perform(a, hit.action);
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            if wparam.0 == VK_ESCAPE.0 as usize {
                hide(app());
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if wparam.0 & 0xFFFF == WA_INACTIVE as usize {
                hide(app());
            }
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

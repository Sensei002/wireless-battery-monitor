//! Device glyph rendering: tray icons and in-panel artwork.

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::GdiPlus::*;
use windows::Win32::UI::WindowsAndMessaging::{CreateIconIndirect, HICON, ICONINFO};

use crate::config::IconStyle;
use crate::devices::DeviceKind;
use crate::gp::{self, FMT_PARGB};
use crate::theme;

/// "--" when the device did not report a level.
pub fn percent_text(percent: Option<u8>) -> String {
    match percent {
        Some(p) => format!("{}%", p),
        None => "--".to_string(),
    }
}

fn stroke_width(h: f32) -> f32 {
    (h * 0.12).max(1.15)
}

/// Draw a device silhouette inside the given box.
pub unsafe fn draw_glyph(
    g: *mut GpGraphics,
    kind: DeviceKind,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    argb: u32,
) {
    if g.is_null() || w <= 1.0 || h <= 1.0 {
        return;
    }
    match kind {
        DeviceKind::Mouse => draw_mouse(g, x, y, w, h, argb),
        DeviceKind::Keyboard => draw_keyboard(g, x, y, w, h, argb),
        DeviceKind::Headset => draw_headset(g, x, y, w, h, argb),
        DeviceKind::Other => draw_wireless(g, x, y, w, h, argb),
    }
}

unsafe fn draw_mouse(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, argb: u32) {
    let bw = (w * 0.60).min(h * 0.72);
    let bh = h * 0.96;
    let bx = x + (w - bw) * 0.5;
    let by = y + (h - bh) * 0.5;
    let lw = stroke_width(h);
    gp::stroke_round_rect(g, bx, by, bw, bh, bw * 0.5, lw, argb);
    let mid = bx + bw * 0.5;
    // Left/right button split.
    gp::stroke_line(g, mid, by + lw * 0.5, mid, by + bh * 0.34, lw, argb);
    // Scroll wheel slot.
    let wheel_w = bw * 0.26;
    let wheel_h = (bh * 0.07).max(1.0);
    gp::fill_round_rect(
        g,
        mid - wheel_w * 0.5,
        by + bh * 0.13,
        wheel_w,
        wheel_h,
        wheel_h * 0.5,
        argb,
    );
}

unsafe fn draw_keyboard(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, argb: u32) {
    let kw = w * 0.98;
    let kh = h * 0.60;
    let kx = x + (w - kw) * 0.5;
    let ky = y + (h - kh) * 0.5;
    let lw = stroke_width(h);
    gp::stroke_round_rect(g, kx, ky, kw, kh, kh * 0.20, lw, argb);
    let inset = kh * 0.30;
    let y1 = ky + kh * 0.36;
    let y2 = ky + kh * 0.66;
    gp::stroke_line(g, kx + inset, y1, kx + kw - inset, y1, lw * 0.8, argb);
    gp::stroke_line(g, kx + inset, y2, kx + kw - inset, y2, lw * 0.8, argb);
}

unsafe fn draw_headset(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, argb: u32) {
    let lw = stroke_width(h);
    let bw = w * 0.82;
    let bx = x + (w - bw) * 0.5;
    let band_h = h * 0.68;
    // Head band.
    gp::stroke_arc(g, bx, y + h * 0.03, bw, band_h, 180.0, 180.0, lw, argb);
    // Ear cups.
    let cup_w = (w * 0.22).max(2.0);
    let cup_h = h * 0.50;
    let cup_y = y + h * 0.34;
    gp::fill_round_rect(
        g,
        bx - cup_w * 0.30,
        cup_y,
        cup_w,
        cup_h,
        cup_w * 0.45,
        argb,
    );
    gp::fill_round_rect(
        g,
        bx + bw - cup_w * 0.70,
        cup_y,
        cup_w,
        cup_h,
        cup_w * 0.45,
        argb,
    );
}

unsafe fn draw_wireless(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, argb: u32) {
    let lw = stroke_width(h);
    let cx = x + w * 0.5;
    let base = y + h * 0.74;
    let r = (w * 0.11).max(1.2);
    gp::fill_ellipse(g, cx, base, r, r, argb);
    let d1 = w * 0.46;
    gp::stroke_arc(
        g,
        cx - d1 * 0.5,
        base - d1 * 0.5,
        d1,
        d1,
        200.0,
        140.0,
        lw * 0.9,
        argb,
    );
    let d2 = w * 0.84;
    gp::stroke_arc(
        g,
        cx - d2 * 0.5,
        base - d2 * 0.5,
        d2,
        d2,
        205.0,
        130.0,
        lw * 0.9,
        argb,
    );
}

/// 3x5 pixel digits, kept crisp at the 16 px tray size where a font would blur.
const TINY_DIGITS: [[u8; 5]; 10] = [
    [0b111, 0b101, 0b101, 0b101, 0b111],
    [0b010, 0b110, 0b010, 0b010, 0b111],
    [0b111, 0b001, 0b111, 0b100, 0b111],
    [0b111, 0b001, 0b111, 0b001, 0b111],
    [0b101, 0b101, 0b111, 0b001, 0b001],
    [0b111, 0b100, 0b111, 0b001, 0b111],
    [0b111, 0b100, 0b111, 0b101, 0b111],
    [0b111, 0b001, 0b010, 0b010, 0b010],
    [0b111, 0b101, 0b111, 0b101, 0b111],
    [0b111, 0b101, 0b111, 0b001, 0b111],
];

/// Width of one tiny glyph, including the one-cell gap after it.
const TINY_ADVANCE: f32 = 4.0;

unsafe fn draw_tiny_text(
    g: *mut GpGraphics,
    text: &str,
    cx: f32,
    bottom: f32,
    cell: f32,
    argb: u32,
) {
    let count = text.chars().count() as f32;
    if count <= 0.0 {
        return;
    }
    let width = (count * TINY_ADVANCE - 1.0) * cell;
    let left = (cx - width * 0.5).round();
    let top = (bottom - 5.0 * cell).round();
    for (index, ch) in text.chars().enumerate() {
        let rows = match ch {
            '0'..='9' => TINY_DIGITS[(ch as u8 - b'0') as usize],
            '-' => [0b000, 0b000, 0b111, 0b000, 0b000],
            _ => continue,
        };
        let gx = left + index as f32 * TINY_ADVANCE * cell;
        for (row, bits) in rows.iter().enumerate() {
            for col in 0..3 {
                if bits & (1 << (2 - col)) != 0 {
                    gp::fill_rect(
                        g,
                        gx + col as f32 * cell,
                        top + row as f32 * cell,
                        cell,
                        cell,
                        argb,
                    );
                }
            }
        }
    }
}

fn draw_tray(
    g: *mut GpGraphics,
    kind: DeviceKind,
    style: IconStyle,
    percent: Option<u8>,
    charging: bool,
    s: f32,
) {
    unsafe {
        let fg = theme::tray_glyph_color();
        let light_taskbar = theme::taskbar_is_light();
        let level = match percent {
            Some(p) => theme::level_color(p, charging),
            None => fg,
        };
        match style {
            IconStyle::Number => {
                let txt = match percent {
                    Some(p) => p.to_string(),
                    None => "--".to_string(),
                };
                let em = if txt.len() >= 3 { s * 0.42 } else { s * 0.56 };
                let color = if light_taskbar { fg } else { level };
                let _ = gp::text_centered(g, &txt, 0.0, s * 0.04, s, s * 0.76, em, true, color);
            }
            IconStyle::Glyph => {
                // The percentage sits under the shape, replacing the old level
                // bar. A 3x5 pixel font stays sharp at the 16 px tray size.
                let cell = (s / 16.0).round().clamp(1.0, 3.0);
                let text_h = 5.0 * cell;
                let glyph_h = (s - text_h - 1.0).max(5.0);
                let gw = (s * 0.92).min(glyph_h * 1.2);
                draw_glyph(g, kind, (s - gw) * 0.5, 0.0, gw, glyph_h, fg);
                let txt = match percent {
                    Some(p) => p.to_string(),
                    None => "--".to_string(),
                };
                let color = if light_taskbar { fg } else { level };
                draw_tiny_text(g, &txt, s * 0.5, s - 1.0, cell, color);
            }
        }
    }
}

/// Render a notification area icon.
pub fn tray_icon(
    kind: DeviceKind,
    style: IconStyle,
    percent: Option<u8>,
    charging: bool,
    size: i32,
) -> Option<HICON> {
    let size = size.max(16);
    unsafe {
        let stride = size * 4;
        let buf = vec![0u8; (stride * size) as usize];
        let mut bmp: *mut GpBitmap = null_mut();
        if GdipCreateBitmapFromScan0(size, size, stride, FMT_PARGB, Some(buf.as_ptr()), &mut bmp).0
            != 0
            || bmp.is_null()
        {
            return None;
        }
        let mut g: *mut GpGraphics = null_mut();
        if GdipGetImageGraphicsContext(bmp as *mut GpImage, &mut g).0 != 0 || g.is_null() {
            let _ = GdipDisposeImage(bmp as *mut GpImage);
            return None;
        }
        let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
        let _ = GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
        let _ = GdipSetTextRenderingHint(g, TextRenderingHintAntiAlias);
        let _ = GdipSetCompositingQuality(g, CompositingQualityHighQuality);
        let _ = GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);

        draw_tray(g, kind, style, percent, charging, size as f32);

        let _ = GdipDeleteGraphics(g);
        let _ = GdipDisposeImage(bmp as *mut GpImage);

        make_hicon(&buf, size)
    }
}

fn make_hicon(buf: &[u8], size: i32) -> Option<HICON> {
    unsafe {
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = size;
        bmi.bmiHeader.biHeight = -size;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;

        let mut bits: *mut c_void = null_mut();
        let dib = CreateDIBSection(None, &bmi, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        if bits.is_null() {
            let _ = DeleteObject(HGDIOBJ(dib.0));
            return None;
        }
        let len = (size * size * 4) as usize;
        let dst = std::slice::from_raw_parts_mut(bits as *mut u8, len);
        // GDI+ produced premultiplied BGRA; icons want straight alpha.
        for i in 0..(size * size) as usize {
            let a = buf[i * 4 + 3];
            if a == 0 || a == 255 {
                dst[i * 4..i * 4 + 4].copy_from_slice(&buf[i * 4..i * 4 + 4]);
                if a == 0 {
                    dst[i * 4..i * 4 + 4].fill(0);
                }
                continue;
            }
            let af = a as u32;
            for c in 0..3 {
                let v = (buf[i * 4 + c] as u32 * 255 + af / 2) / af;
                dst[i * 4 + c] = v.min(255) as u8;
            }
            dst[i * 4 + 3] = a;
        }

        let mask_stride = ((size + 15) / 16 * 2) as usize;
        let mask_bits = vec![0u8; mask_stride * size as usize];
        let mask = CreateBitmap(size, size, 1, 1, Some(mask_bits.as_ptr() as *const c_void));

        let info = ICONINFO {
            fIcon: BOOL(1),
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask,
            hbmColor: dib,
        };
        let icon = CreateIconIndirect(&info).ok();
        let _ = DeleteObject(HGDIOBJ(mask.0));
        let _ = DeleteObject(HGDIOBJ(dib.0));
        icon
    }
}

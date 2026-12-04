//! Thin safe-ish wrappers around the GDI+ flat API used for drawing.

use std::ffi::c_void;
use std::ptr::null_mut;

use windows::core::PCWSTR;
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::Graphics::GdiPlus::*;

use crate::util::wide;

/// PixelFormat32bppPARGB from gdipluspixelformats.h
pub const FMT_PARGB: i32 = 0x000E_200B;

pub fn startup() -> usize {
    let mut token: usize = 0;
    unsafe {
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            DebugEventCallback: 0,
            SuppressBackgroundThread: Default::default(),
            SuppressExternalCodecs: Default::default(),
        };
        let _ = GdiplusStartup(&mut token, &input, null_mut());
    }
    token
}

pub fn shutdown(token: usize) {
    unsafe {
        GdiplusShutdown(token);
    }
}

/// A solid fill brush that frees itself.
pub struct Brush(pub *mut GpSolidFill);

impl Brush {
    pub fn new(argb: u32) -> Self {
        let mut b: *mut GpSolidFill = null_mut();
        unsafe {
            let _ = GdipCreateSolidFill(argb, &mut b);
        }
        Brush(b)
    }

    pub fn raw(&self) -> *mut GpBrush {
        self.0 as *mut GpBrush
    }
}

impl Drop for Brush {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = GdipDeleteBrush(self.0 as *mut GpBrush);
            }
        }
    }
}

/// A pen that frees itself.
pub struct Pen(pub *mut GpPen);

impl Pen {
    pub fn new(argb: u32, width: f32) -> Self {
        let mut p: *mut GpPen = null_mut();
        unsafe {
            let _ = GdipCreatePen1(argb, width, UnitPixel, &mut p);
            let _ = GdipSetPenStartCap(p, LineCapRound);
            let _ = GdipSetPenEndCap(p, LineCapRound);
            let _ = GdipSetPenLineJoin(p, LineJoinRound);
            let _ = GdipSetPenMiterLimit(p, 2.0);
        }
        Pen(p)
    }

    pub fn raw(&self) -> *mut GpPen {
        self.0
    }
}

impl Drop for Pen {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = GdipDeletePen(self.0);
            }
        }
    }
}

/// Build a rounded rectangle path. The caller owns the returned path.
pub unsafe fn round_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> *mut GpPath {
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path).0 != 0 {
        return null_mut();
    }
    let r = radius.min(w / 2.0).min(h / 2.0).max(0.0);
    if r <= 0.01 {
        let _ = GdipAddPathRectangle(path, x, y, w, h);
        return path;
    }
    let d = r * 2.0;
    let _ = GdipAddPathArc(path, x, y, d, d, 180.0, 90.0);
    let _ = GdipAddPathArc(path, x + w - d, y, d, d, 270.0, 90.0);
    let _ = GdipAddPathArc(path, x + w - d, y + h - d, d, d, 0.0, 90.0);
    let _ = GdipAddPathArc(path, x, y + h - d, d, d, 90.0, 90.0);
    let _ = GdipClosePathFigure(path);
    path
}

/// Fill a rounded rectangle.
pub unsafe fn fill_round_rect(
    g: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    argb: u32,
) {
    if g.is_null() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let path = round_rect_path(x, y, w, h, r);
    if path.is_null() {
        return;
    }
    let brush = Brush::new(argb);
    let _ = GdipFillPath(g, brush.raw(), path);
    let _ = GdipDeletePath(path);
}

/// Stroke a rounded rectangle.
pub unsafe fn stroke_round_rect(
    g: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
    width: f32,
    argb: u32,
) {
    if g.is_null() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let path = round_rect_path(x, y, w, h, r);
    if path.is_null() {
        return;
    }
    let pen = Pen::new(argb, width);
    let _ = GdipDrawPath(g, pen.raw(), path);
    let _ = GdipDeletePath(path);
}

/// Fill an ellipse.
pub unsafe fn fill_ellipse(g: *mut GpGraphics, cx: f32, cy: f32, rx: f32, ry: f32, argb: u32) {
    if g.is_null() || rx <= 0.0 || ry <= 0.0 {
        return;
    }
    let brush = Brush::new(argb);
    let _ = GdipFillEllipse(g, brush.raw(), cx - rx, cy - ry, rx * 2.0, ry * 2.0);
}

/// Stroke an arc (degrees, clockwise from 3 o'clock).
pub unsafe fn stroke_arc(
    g: *mut GpGraphics,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    start: f32,
    sweep: f32,
    width: f32,
    argb: u32,
) {
    if g.is_null() {
        return;
    }
    let mut path: *mut GpPath = null_mut();
    if GdipCreatePath(FillModeAlternate, &mut path).0 != 0 {
        return;
    }
    let _ = GdipAddPathArc(path, x, y, w, h, start, sweep);
    let pen = Pen::new(argb, width);
    let _ = GdipDrawPath(g, pen.raw(), path);
    let _ = GdipDeletePath(path);
}

/// Draw a straight line.
pub unsafe fn stroke_line(
    g: *mut GpGraphics,
    x1: f32,
    y1: f32,
    x2: f32,
    y2: f32,
    width: f32,
    argb: u32,
) {
    if g.is_null() {
        return;
    }
    let pen = Pen::new(argb, width);
    let _ = GdipDrawLine(g, pen.raw(), x1, y1, x2, y2);
}

/// Draw an axis-aligned filled rectangle.
pub unsafe fn fill_rect(g: *mut GpGraphics, x: f32, y: f32, w: f32, h: f32, argb: u32) {
    if g.is_null() || w <= 0.0 || h <= 0.0 {
        return;
    }
    let brush = Brush::new(argb);
    let _ = GdipFillRectangle(g, brush.raw(), x, y, w, h);
}

/// Draw text centred inside a rectangle using Segoe UI.
pub unsafe fn text_centered(
    g: *mut GpGraphics,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size_px: f32,
    bold: bool,
    argb: u32,
) -> bool {
    text_aligned(
        g,
        text,
        x,
        y,
        w,
        h,
        size_px,
        bold,
        argb,
        StringAlignmentCenter,
        StringAlignmentCenter,
    )
}

/// Draw text with explicit horizontal and vertical alignment.
pub unsafe fn text_aligned(
    g: *mut GpGraphics,
    text: &str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    size_px: f32,
    bold: bool,
    argb: u32,
    align: StringAlignment,
    valign: StringAlignment,
) -> bool {
    if g.is_null() || text.is_empty() {
        return false;
    }
    let mut family: *mut GpFontFamily = null_mut();
    let family_name = wide(crate::theme::FONT);
    if GdipCreateFontFamilyFromName(PCWSTR(family_name.as_ptr()), null_mut(), &mut family).0 != 0 {
        return false;
    }
    let style = if bold { FontStyleBold.0 } else { 0 };
    let mut font: *mut GpFont = null_mut();
    let mut ok = GdipCreateFont(family, size_px, style, UnitPixel, &mut font).0 == 0;
    if ok {
        let mut format: *mut GpStringFormat = null_mut();
        if GdipCreateStringFormat(0, 0, &mut format).0 == 0 {
            let _ = GdipSetStringFormatAlign(format, align);
            let _ = GdipSetStringFormatLineAlign(format, valign);
            let _ = GdipSetStringFormatFlags(format, StringFormatFlagsNoWrap.0);
            let _ = GdipSetStringFormatTrimming(format, StringTrimmingNone);
            let rect = RectF {
                X: x,
                Y: y,
                Width: w,
                Height: h,
            };
            let text_w = wide(text);
            let brush = Brush::new(argb);
            ok = GdipDrawString(
                g,
                PCWSTR(text_w.as_ptr()),
                text.chars().count() as i32,
                font,
                &rect,
                format,
                brush.raw(),
            )
            .0 == 0;
            let _ = GdipDeleteStringFormat(format);
        } else {
            ok = false;
        }
        let _ = GdipDeleteFont(font);
    }
    let _ = GdipDeleteFontFamily(family);
    ok
}

/// Create a graphics context for a DC.
pub unsafe fn from_hdc(hdc: HDC) -> *mut GpGraphics {
    let mut g: *mut GpGraphics = null_mut();
    if GdipCreateFromHDC(hdc, &mut g).0 != 0 {
        return null_mut();
    }
    let _ = GdipSetSmoothingMode(g, SmoothingModeAntiAlias);
    let _ = GdipSetPixelOffsetMode(g, PixelOffsetModeHighQuality);
    let _ = GdipSetTextRenderingHint(g, TextRenderingHintAntiAliasGridFit);
    let _ = GdipSetCompositingQuality(g, CompositingQualityHighQuality);
    let _ = GdipSetInterpolationMode(g, InterpolationModeHighQualityBicubic);
    g
}

pub unsafe fn delete_graphics(g: *mut GpGraphics) {
    if !g.is_null() {
        let _ = GdipDeleteGraphics(g);
    }
}

/// An ARGB colour with an explicit alpha, used for translucent overlays.
pub fn alpha(argb: u32, a: u8) -> u32 {
    (argb & 0x00FF_FFFF) | ((a as u32) << 24)
}

#[allow(dead_code)]
pub fn _keep_c_void(_: *mut c_void) {}

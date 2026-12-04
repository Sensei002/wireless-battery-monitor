//! Notification area plumbing.

use windows::Win32::Foundation::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::util::copy_to_wbuf;

/// Tray callback message (version 4 packing).
pub const WM_TRAY: u32 = WM_APP + 1;
/// Worker thread finished a scan.
pub const WM_SCAN_DONE: u32 = WM_APP + 2;
/// Another instance asked us to open the panel.
pub const WM_SHOW_PANEL: u32 = WM_APP + 3;

fn notify_data(hwnd: HWND, id: u32, icon: HICON, tip: &str) -> NOTIFYICONDATAW {
    let mut nid = NOTIFYICONDATAW::default();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = id;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP | NIF_SHOWTIP;
    nid.uCallbackMessage = WM_TRAY;
    nid.hIcon = icon;
    nid.Anonymous.uVersion = NOTIFYICON_VERSION_4;
    copy_to_wbuf(&mut nid.szTip, tip);
    nid
}

pub fn add(hwnd: HWND, id: u32, icon: HICON, tip: &str) -> bool {
    unsafe {
        let nid = notify_data(hwnd, id, icon, tip);
        if !Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            return false;
        }
        let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
        true
    }
}

pub fn update(hwnd: HWND, id: u32, icon: HICON, tip: &str) -> bool {
    unsafe {
        let nid = notify_data(hwnd, id, icon, tip);
        Shell_NotifyIconW(NIM_MODIFY, &nid).as_bool()
    }
}

pub fn remove(hwnd: HWND, id: u32) {
    unsafe {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = id;
        let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
    }
}

/// Show a balloon notification on a tray icon.
pub fn notify(hwnd: HWND, id: u32, title: &str, message: &str) {
    unsafe {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = id;
        nid.uFlags = NIF_INFO;
        nid.dwInfoFlags = NIIF_WARNING;
        copy_to_wbuf(&mut nid.szInfoTitle, title);
        copy_to_wbuf(&mut nid.szInfo, message);
        let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
    }
}

/// Screen rectangle that the given tray icon currently occupies.
pub fn icon_rect(hwnd: HWND, id: u32) -> Option<RECT> {
    unsafe {
        let identifier = NOTIFYICONIDENTIFIER {
            cbSize: std::mem::size_of::<NOTIFYICONIDENTIFIER>() as u32,
            hWnd: hwnd,
            uID: id,
            ..Default::default()
        };
        Shell_NotifyIconGetRect(&identifier).ok()
    }
}

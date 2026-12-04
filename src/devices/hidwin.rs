//! Raw HID plumbing shared by the HID++ and generic HID backends.

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::*;

use crate::util::wide;

#[derive(Clone, Debug)]
pub struct HidInfo {
    pub path: String,
    pub vid: u16,
    pub pid: u16,
    pub product: String,
    pub usage_page: u16,
    pub usage: u16,
    pub input_len: u16,
    pub output_len: u16,
    pub feature_len: u16,
}

impl HidInfo {
    /// True when this is one of the HID++ short/long transport collections.
    pub fn is_hidpp(&self) -> bool {
        self.usage_page == 0xFF00 && (self.usage == 0x0001 || self.usage == 0x0002)
    }
}

/// Enumerate every present HID interface together with its descriptors.
pub fn interfaces() -> Vec<HidInfo> {
    let mut out = Vec::new();
    crate::util::diag_log("hidwin: enum start");
    unsafe {
        let guid = HidD_GetHidGuid();
        let Ok(set) = SetupDiGetClassDevsW(
            Some(&guid),
            PCWSTR::null(),
            HWND::default(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        ) else {
            return out;
        };

        crate::util::diag_log("hidwin: set ok");
        let mut index = 0u32;
        loop {
            let mut did = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                ..Default::default()
            };
            if SetupDiEnumDeviceInterfaces(set, None, &guid, index, &mut did).is_err() {
                break;
            }
            index += 1;

            let mut needed = 0u32;
            let _ = SetupDiGetDeviceInterfaceDetailW(set, &did, None, 0, Some(&mut needed), None);
            if needed == 0 || needed > 8192 {
                continue;
            }
            let mut buffer = vec![0u8; needed as usize];
            let detail = buffer.as_mut_ptr() as *mut SP_DEVICE_INTERFACE_DETAIL_DATA_W;
            (*detail).cbSize = std::mem::size_of::<SP_DEVICE_INTERFACE_DETAIL_DATA_W>() as u32;
            if SetupDiGetDeviceInterfaceDetailW(
                set,
                &did,
                Some(detail),
                needed,
                Some(&mut needed),
                None,
            )
            .is_err()
            {
                continue;
            }

            // The path lives in a packed struct, so copy it out by hand.
            let base = std::ptr::addr_of!((*detail).DevicePath) as *const u16;
            let mut len = 0usize;
            while len < 1024 && *base.add(len) != 0 {
                len += 1;
            }
            let path = String::from_utf16_lossy(std::slice::from_raw_parts(base, len));

            crate::util::diag_log(&format!("hidwin: path[{}] {}", index - 1, path));
            if let Some(info) = probe(&path) {
                out.push(info);
            }
        }
        let _ = SetupDiDestroyDeviceInfoList(set);
    }
    out
}

/// Open a path with query-only access and read its descriptors.
fn probe(path: &str) -> Option<HidInfo> {
    unsafe {
        crate::util::diag_log("hidwin: probe open");
        let handle = open(path, false)?;
        crate::util::diag_log("hidwin: probe opened");
        let mut attributes = HIDD_ATTRIBUTES {
            Size: std::mem::size_of::<HIDD_ATTRIBUTES>() as u32,
            ..Default::default()
        };
        let ok = HidD_GetAttributes(handle, &mut attributes).as_bool();
        crate::util::diag_log(&format!(
            "hidwin: probe attr ok={} vid={:04X} pid={:04X}",
            ok, attributes.VendorID, attributes.ProductID
        ));
        // Do NOT ask for the product string here: HidD_GetProductString is a
        // synchronous control transfer and takes five seconds on every
        // interface of a sleeping 2.4 GHz dongle, which stalls the whole scan.
        // Backends fetch it lazily once the device has answered.
        let caps = if ok { caps(handle) } else { None };
        crate::util::diag_log(&format!("hidwin: probe caps done={}", caps.is_some()));
        let _ = CloseHandle(handle);
        crate::util::diag_log("hidwin: probe closed");
        if !ok {
            return None;
        }
        let caps = caps?;
        Some(HidInfo {
            path: path.to_string(),
            vid: attributes.VendorID,
            pid: attributes.ProductID,
            product: String::new(),
            usage_page: caps.UsagePage,
            usage: caps.Usage,
            input_len: caps.InputReportByteLength,
            output_len: caps.OutputReportByteLength,
            feature_len: caps.FeatureReportByteLength,
        })
    }
}

/// Open a HID device. rw requests read/write access, which report I/O needs.
pub unsafe fn open(path: &str, rw: bool) -> Option<HANDLE> {
    let desired: u32 = if rw { 0x8000_0000 | 0x4000_0000 } else { 0 };
    let wpath = wide(path);
    let handle = CreateFileW(
        PCWSTR(wpath.as_ptr()),
        desired,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        None,
        OPEN_EXISTING,
        FILE_FLAGS_AND_ATTRIBUTES(FILE_FLAG_OVERLAPPED.0),
        None,
    )
    .ok()?;
    if handle.is_invalid() {
        return None;
    }
    Some(handle)
}

pub unsafe fn close(handle: HANDLE) {
    if !handle.is_invalid() {
        let _ = CloseHandle(handle);
    }
}

pub unsafe fn product_string(handle: HANDLE) -> String {
    let mut buf = [0u16; 128];
    if HidD_GetProductString(
        handle,
        buf.as_mut_ptr() as *mut c_void,
        (buf.len() * 2) as u32,
    )
    .as_bool()
    {
        crate::util::sanitize(&crate::util::from_wide(&buf))
    } else {
        String::new()
    }
}

pub unsafe fn caps(handle: HANDLE) -> Option<HIDP_CAPS> {
    let mut preparsed = PHIDP_PREPARSED_DATA::default();
    if !HidD_GetPreparsedData(handle, &mut preparsed).as_bool() || preparsed.0 == 0 {
        return None;
    }
    let mut caps = HIDP_CAPS::default();
    let ok = HidP_GetCaps(preparsed, &mut caps).0 >= 0;
    let _ = HidD_FreePreparsedData(preparsed);
    if ok {
        Some(caps)
    } else {
        None
    }
}

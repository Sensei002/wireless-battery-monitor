//! Backend 3: standard HID battery strength reports.
//!
//! Many wireless peripherals expose HID Usage Page 0x06 (Generic Device
//! Controls) / Usage 0x20 (Battery Strength) in an input or feature report.
//! The value is read on demand with HidD_GetInputReport / HidD_GetFeature.

use std::ffi::c_void;

use windows::Win32::Devices::HumanInterfaceDevice::*;
use windows::Win32::Foundation::*;

use super::hidwin::{self, HidInfo};
use super::{classify, clean_name, Device, Source, Transport};

const USAGE_PAGE_GENERIC_DEVICE_CONTROLS: u16 = 0x0006;
const USAGE_BATTERY_STRENGTH: u16 = 0x0020;

pub fn scan(out: &mut Vec<Device>) {
    let interfaces = hidwin::interfaces();
    for info in &interfaces {
        if info.is_hidpp() {
            continue;
        }
        if let Some(device) = probe(info) {
            out.push(device);
        }
    }
}

fn probe(info: &HidInfo) -> Option<Device> {
    unsafe {
        let handle = hidwin::open(&info.path, true)?;
        let result = read_battery(handle, info);
        // Only a device that just answered a battery report can be expected to
        // answer the product-string control transfer quickly.
        let product = if result.is_some() {
            hidwin::product_string(handle)
        } else {
            String::new()
        };
        hidwin::close(handle);
        let (percent, charging) = result?;

        let cleaned = clean_name(&product);
        let name = if cleaned.is_empty() {
            crate::util::sanitize(&product)
        } else {
            cleaned
        };
        if name.is_empty() {
            return None;
        }
        Some(Device {
            key: format!("hidbat:{:016X}", fnv1a(&info.path)),
            kind: classify(&name, "", ""),
            transport: if info.vid == 0x046D {
                Transport::UsbReceiver
            } else {
                Transport::Usb
            },
            name,
            percent,
            charging,
            source: Source::HidBattery,
        })
    }
}

unsafe fn read_battery(handle: HANDLE, info: &HidInfo) -> Option<(Option<u8>, bool)> {
    let mut preparsed = PHIDP_PREPARSED_DATA::default();
    if !HidD_GetPreparsedData(handle, &mut preparsed).as_bool() || preparsed.0 == 0 {
        return None;
    }

    let input = find_cap(preparsed, HidP_Input);
    let feature = if input.is_none() {
        find_cap(preparsed, HidP_Feature)
    } else {
        None
    };

    let result = match (input, feature) {
        (Some(caps), _) => read_report(handle, info, &caps, true),
        (None, Some(caps)) => read_report(handle, info, &caps, false),
        (None, None) => None,
    };
    let _ = HidD_FreePreparsedData(preparsed);
    result
}

unsafe fn find_cap(
    preparsed: PHIDP_PREPARSED_DATA,
    kind: HIDP_REPORT_TYPE,
) -> Option<HIDP_VALUE_CAPS> {
    let mut caps = vec![HIDP_VALUE_CAPS::default(); 64];
    let mut count: u16 = caps.len() as u16;
    let status = HidP_GetValueCaps(kind, caps.as_mut_ptr(), &mut count, preparsed);
    if status.0 < 0 || count == 0 {
        return None;
    }
    let count = (count as usize).min(caps.len());
    for caps in caps.into_iter().take(count) {
        if caps.UsagePage != USAGE_PAGE_GENERIC_DEVICE_CONTROLS {
            continue;
        }
        let usage = if caps.IsRange.as_bool() {
            caps.Anonymous.Range.UsageMin
        } else {
            caps.Anonymous.NotRange.Usage
        };
        if usage == USAGE_BATTERY_STRENGTH {
            return Some(caps);
        }
    }
    None
}

unsafe fn read_report(
    handle: HANDLE,
    info: &HidInfo,
    caps: &HIDP_VALUE_CAPS,
    input: bool,
) -> Option<(Option<u8>, bool)> {
    let requested = if input {
        info.input_len as usize
    } else {
        info.feature_len as usize
    };
    let length = requested.clamp(8, 1024);
    let mut buffer = vec![0u8; length];
    buffer[0] = caps.ReportID;
    let ok = if input {
        HidD_GetInputReport(handle, buffer.as_mut_ptr() as *mut c_void, length as u32).as_bool()
    } else {
        HidD_GetFeature(handle, buffer.as_mut_ptr() as *mut c_void, length as u32).as_bool()
    };
    if !ok {
        return None;
    }
    let raw = extract(&buffer, caps.BitField as u32, caps.BitSize as u32);
    if raw == 0 {
        return None;
    }
    let percent = if raw <= 100 {
        raw as u8
    } else if caps.LogicalMax > 0 {
        ((raw as u64 * 100 / caps.LogicalMax as u64).min(100)) as u8
    } else {
        return None;
    };
    Some((Some(percent), false))
}

/// Pull an unsigned bit field out of a HID report (report id excluded).
fn extract(report: &[u8], bit_offset: u32, bit_size: u32) -> u32 {
    let mut value = 0u32;
    for index in 0..bit_size.min(32) {
        let bit = bit_offset + index;
        let byte = 1 + (bit / 8) as usize;
        if byte >= report.len() {
            break;
        }
        if report[byte] & (1u8 << (bit % 8)) != 0 {
            value |= 1u32 << index;
        }
    }
    value
}

fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

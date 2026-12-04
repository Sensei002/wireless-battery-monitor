//! Backend 1: devices that publish DEVPKEY_Bluetooth_BatteryLevel.
//!
//! Windows fills that property for every Bluetooth peripheral whose transport
//! reports a level, including the Hands-Free AG node of Bluetooth headsets.

use windows::core::{GUID, PCWSTR};
use windows::Win32::Devices::DeviceAndDriverInstallation::*;
use windows::Win32::Devices::Properties::DEVPROPKEY;

use super::{
    battery_from_bytes, classify, clean_name, devnode_prop, is_noise, prop_string, Device, Source,
    Transport,
};
use crate::util::{from_wide, sanitize, wide};

const CM_GETIDLIST_FILTER_PRESENT: u32 = 0x0000_0100;

const DEVPKEY_BT_BATTERY: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x104ea319_6ee2_4701_bd47_8ddbf425bbe5),
    pid: 2,
};
const DEVPKEY_DEVICE_DESC: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 2,
};
const DEVPKEY_DEVICE_CLASS: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 9,
};
const DEVPKEY_FRIENDLY_NAME: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0),
    pid: 14,
};
const DEVPKEY_BUS_REPORTED: DEVPROPKEY = DEVPROPKEY {
    fmtid: GUID::from_u128(0x540b947e_8b40_45bc_a8a2_6a0b894cbda2),
    pid: 4,
};

pub fn scan(out: &mut Vec<Device>) {
    unsafe {
        let mut size = 0u32;
        if CM_Get_Device_ID_List_SizeW(&mut size, PCWSTR::null(), CM_GETIDLIST_FILTER_PRESENT)
            != CR_SUCCESS
            || size == 0
        {
            return;
        }
        let mut list = vec![0u16; size as usize];
        if CM_Get_Device_ID_ListW(PCWSTR::null(), &mut list, CM_GETIDLIST_FILTER_PRESENT)
            != CR_SUCCESS
        {
            return;
        }

        let mut pos = 0usize;
        while pos < list.len() && list[pos] != 0 {
            let mut end = pos;
            while end < list.len() && list[end] != 0 {
                end += 1;
            }
            let instance = from_wide(&list[pos..end]);
            pos = end + 1;
            if instance.is_empty() {
                continue;
            }
            if let Some(device) = inspect(&instance) {
                out.push(device);
            }
        }
    }
}

unsafe fn inspect(instance: &str) -> Option<Device> {
    let mut devinst = 0u32;
    let id = wide(instance);
    if CM_Locate_DevNodeW(&mut devinst, PCWSTR(id.as_ptr()), CM_LOCATE_DEVNODE_NORMAL) != CR_SUCCESS
    {
        return None;
    }

    let (_, battery) = devnode_prop(devinst, &DEVPKEY_BT_BATTERY)?;
    let percent = battery_from_bytes(&battery)?;

    let class = match devnode_prop(devinst, &DEVPKEY_DEVICE_CLASS) {
        Some((_, bytes)) => prop_string(&bytes),
        None => String::new(),
    };
    if class.eq_ignore_ascii_case("Battery") {
        return None;
    }

    let mut candidates: Vec<String> = Vec::new();
    for key in [
        &DEVPKEY_BUS_REPORTED,
        &DEVPKEY_FRIENDLY_NAME,
        &DEVPKEY_DEVICE_DESC,
    ] {
        if let Some((_, bytes)) = devnode_prop(devinst, key) {
            let text = sanitize(&prop_string(&bytes));
            if !text.is_empty() {
                candidates.push(text);
            }
        }
    }
    let raw = best_name(&candidates)?;
    let cleaned = clean_name(&raw);
    let name = if cleaned.is_empty() { raw } else { cleaned };
    if is_noise(&name, &class, instance) {
        return None;
    }

    Some(Device {
        key: format!("cm:{}", instance),
        kind: classify(&name, &class, instance),
        transport: transport_for(instance, &name),
        name,
        percent: Some(percent),
        charging: false,
        source: Source::DeviceProperty,
    })
}

/// Prefer a descriptive name over the generic placeholders Windows uses.
fn best_name(candidates: &[String]) -> Option<String> {
    const GENERIC: &[&str] = &[
        "hid-compliant",
        "usb input device",
        "bluetooth device",
        "generic bluetooth radio",
        "microsoft",
        "wireless radio",
        "figure",
    ];
    let mut best: Option<(usize, &String)> = None;
    for candidate in candidates {
        let lower = candidate.to_lowercase();
        let mut score = candidate.chars().count();
        if GENERIC.iter().any(|g| lower.contains(g)) {
            score = score.saturating_sub(24);
        }
        if lower.contains("hands-free") || lower.contains("avrcp") {
            score += 3;
        }
        if best.map(|(s, _)| score > s).unwrap_or(true) {
            best = Some((score, candidate));
        }
    }
    best.map(|(_, c)| c.clone())
}

fn transport_for(instance: &str, name: &str) -> Transport {
    let id = instance.to_uppercase();
    let sep = char::from(92u8);
    if id.starts_with("BTHLE") {
        Transport::BluetoothLe
    } else if id.starts_with("BTHENUM") || id.starts_with("BTHHFENUM") || id.starts_with("BTHPAN") {
        Transport::Bluetooth
    } else if id.starts_with("USB") && id.chars().nth(3) == Some(sep) {
        if name.to_lowercase().contains("receiver") {
            Transport::UsbReceiver
        } else {
            Transport::Usb
        }
    } else if id.starts_with("HID") && id.chars().nth(3) == Some(sep) {
        Transport::Usb
    } else {
        Transport::Unknown
    }
}

//! Backend 2: Logitech HID++ 2.0 battery reporting.
//!
//! Logitech receivers expose a vendor HID collection through which every
//! paired device can be queried on index 1..=6. Devices connected straight
//! over USB/Bluetooth answer on index 0xFF. Battery lives in feature 0x1001
//! (level + status) or the older 0x1000 (voltage) of each paired device.

use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use super::hidwin::{self, HidInfo};
use super::{classify, clean_name, Device, Source, Transport};

const LOGITECH_VID: u16 = 0x046D;

const FEATURE_ROOT: u8 = 0x00;
const FEATURE_BATTERY_VOLTAGE: u16 = 0x1000;
const FEATURE_BATTERY_STATUS: u16 = 0x1001;
const FEATURE_DEVICE_NAME: u16 = 0x0005;

pub fn scan(out: &mut Vec<Device>) {
    let interfaces = hidwin::interfaces();
    for info in interfaces
        .iter()
        .filter(|i| i.vid == LOGITECH_VID && i.is_hidpp())
    {
        match Channel::new(info, 0x0F) {
            Some(mut channel) => unsafe { channel.collect(info, out) },
            None => continue,
        }
    }
}

struct Channel {
    handle: HANDLE,
    event: HANDLE,
    overlapped: OVERLAPPED,
    swid: u8,
    input_len: usize,
}

impl Drop for Channel {
    fn drop(&mut self) {
        unsafe {
            let _ = CancelIoEx(self.handle, None);
            let _ = CloseHandle(self.handle);
            let _ = CloseHandle(self.event);
        }
    }
}

fn win32_code(error: &windows::core::Error) -> u32 {
    let hr = error.code().0 as u32;
    if hr & 0xFFFF_0000 == 0x8007_0000 {
        hr & 0xFFFF
    } else {
        hr
    }
}

impl Channel {
    fn new(info: &HidInfo, swid: u8) -> Option<Channel> {
        if info.output_len < 7 {
            return None;
        }
        unsafe {
            let handle = hidwin::open(&info.path, true)?;
            let event = match CreateEventW(None, BOOL(1), BOOL(0), PCWSTR::null()) {
                Ok(event) if !event.is_invalid() => event,
                _ => {
                    let _ = CloseHandle(handle);
                    return None;
                }
            };
            let mut overlapped = OVERLAPPED::default();
            overlapped.hEvent = event;
            Some(Channel {
                handle,
                event,
                overlapped,
                swid,
                input_len: (info.input_len as usize).clamp(7, 64),
            })
        }
    }

    unsafe fn reset(&mut self) {
        self.overlapped.Internal = 0;
        self.overlapped.InternalHigh = 0;
        let _ = ResetEvent(self.event);
    }

    unsafe fn send(&mut self, dev: u8, feature: u8, func: u8, params: &[u8]) -> bool {
        if params.len() > 16 {
            return false;
        }
        let long = params.len() > 3;
        let len = if long { 20 } else { 7 };
        let mut report = [0u8; 20];
        report[0] = if long { 0x11 } else { 0x10 };
        report[1] = dev;
        report[2] = feature;
        report[3] = (func & 0x07) | (self.swid << 4);
        report[4..4 + params.len()].copy_from_slice(params);
        self.reset();
        let mut written = 0u32;
        match WriteFile(
            self.handle,
            Some(&report[..len]),
            Some(&mut written),
            Some(&mut self.overlapped),
        ) {
            Ok(()) => true,
            Err(error) if win32_code(&error) == ERROR_IO_PENDING.0 => {
                if WaitForSingleObject(self.event, 120) == WAIT_OBJECT_0 {
                    let mut n = 0u32;
                    GetOverlappedResult(self.handle, &self.overlapped, &mut n, BOOL(1)).is_ok()
                } else {
                    let _ = CancelIoEx(self.handle, Some(&self.overlapped));
                    false
                }
            }
            Err(_) => false,
        }
    }

    unsafe fn recv(&mut self, timeout_ms: u32, buf: &mut [u8]) -> usize {
        let len = self.input_len.min(buf.len());
        self.reset();
        let mut read = 0u32;
        let pending = match ReadFile(
            self.handle,
            Some(&mut buf[..len]),
            Some(&mut read),
            Some(&mut self.overlapped),
        ) {
            Ok(()) => false,
            Err(error) => {
                if win32_code(&error) == ERROR_IO_PENDING.0 {
                    true
                } else {
                    return 0;
                }
            }
        };
        if !pending {
            return read as usize;
        }
        if WaitForSingleObject(self.event, timeout_ms) != WAIT_OBJECT_0 {
            let _ = CancelIoEx(self.handle, Some(&self.overlapped));
            let _ = WaitForSingleObject(self.event, 60);
            let mut n = 0u32;
            let _ = GetOverlappedResult(self.handle, &self.overlapped, &mut n, BOOL(0));
            return 0;
        }
        let mut n = 0u32;
        if GetOverlappedResult(self.handle, &self.overlapped, &mut n, BOOL(0)).is_ok() {
            n as usize
        } else {
            0
        }
    }

    /// One HID++ request, answering with the response payload bytes.
    unsafe fn request(
        &mut self,
        dev: u8,
        feature: u8,
        func: u8,
        params: &[u8],
        timeout_ms: u32,
    ) -> Option<Vec<u8>> {
        if !self.send(dev, feature, func, params) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        let mut buf = [0u8; 64];
        loop {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let remaining = (deadline - now).as_millis().max(1) as u32;
            let n = self.recv(remaining, &mut buf);
            if n < 7 {
                return None;
            }
            if buf[0] & 0xF0 != 0x10 {
                continue;
            }
            if buf[1] != dev || buf[2] != feature {
                continue;
            }
            if buf[3] >> 4 != self.swid {
                continue;
            }
            if buf[3] & 0x08 != 0 {
                return None;
            }
            let end = if buf[0] == 0x11 { 20.min(n) } else { 7.min(n) };
            return Some(buf[4..end].to_vec());
        }
    }

    unsafe fn feature_index(&mut self, dev: u8, feature_id: u16) -> Option<u8> {
        let params = [(feature_id >> 8) as u8, (feature_id & 0xFF) as u8];
        let response = self.request(dev, FEATURE_ROOT, 0x00, &params, 50)?;
        let index = *response.first()?;
        if index == 0 {
            None
        } else {
            Some(index)
        }
    }

    unsafe fn device_name(&mut self, dev: u8) -> Option<String> {
        let index = self.feature_index(dev, FEATURE_DEVICE_NAME)?;
        let response = self.request(dev, index, 0x00, &[], 50)?;
        let count = *response.first()? as usize;
        if count == 0 || count > 64 {
            return None;
        }
        let mut bytes: Vec<u8> = Vec::with_capacity(count);
        let mut guard = 0;
        while bytes.len() < count && guard < 8 {
            guard += 1;
            let chunk = match self.request(dev, index, 0x01, &[bytes.len() as u8], 50) {
                Some(chunk) => chunk,
                None => break,
            };
            if chunk.is_empty() {
                break;
            }
            for byte in chunk {
                if bytes.len() >= count {
                    break;
                }
                bytes.push(byte);
            }
        }
        let text: String = bytes
            .iter()
            .take_while(|&&b| b != 0)
            .map(|&b| b as char)
            .collect();
        let text = crate::util::sanitize(&text);
        if text.is_empty() {
            None
        } else {
            Some(text)
        }
    }

    unsafe fn battery(&mut self, dev: u8) -> Option<(Option<u8>, bool)> {
        if let Some(index) = self.feature_index(dev, FEATURE_BATTERY_STATUS) {
            if let Some(response) = self.request(dev, index, 0x00, &[], 60) {
                let level = response.first().copied().unwrap_or(0);
                let status = response.get(1).copied().unwrap_or(0);
                let charging = matches!(status, 1 | 2 | 4);
                let percent = if (1..=100).contains(&level) {
                    Some(level)
                } else if status == 3 {
                    Some(100)
                } else {
                    None
                };
                return Some((percent, charging));
            }
        }
        let index = self.feature_index(dev, FEATURE_BATTERY_VOLTAGE)?;
        let response = self.request(dev, index, 0x00, &[], 60)?;
        let level = response.first().copied().unwrap_or(0);
        let voltage = if response.len() >= 3 {
            u16::from_le_bytes([response[1], response[2]])
        } else {
            0
        };
        let status = response.get(3).copied().unwrap_or(0);
        let charging = matches!(status, 1 | 2 | 4);
        let percent = if (1..=100).contains(&level) {
            Some(level)
        } else {
            voltage_to_percent(voltage)
        };
        Some((percent, charging))
    }

    unsafe fn collect(&mut self, info: &HidInfo, out: &mut Vec<Device>) {
        let path_key = fnv1a(&info.path);
        let bluetooth = is_bluetooth_path(&info.path);
        let mut misses = 0;
        for dev in 1u8..=6 {
            if let Some(device) = self.probe(dev, &info.product, path_key, bluetooth) {
                misses = 0;
                out.push(device);
            } else {
                misses += 1;
                if misses >= 2 {
                    break;
                }
            }
        }
        if let Some(device) = self.probe(0xFF, &info.product, path_key, bluetooth) {
            out.push(device);
        }
    }

    unsafe fn probe(
        &mut self,
        dev: u8,
        product: &str,
        path_key: u64,
        bluetooth: bool,
    ) -> Option<Device> {
        let (percent, charging) = self.battery(dev)?;
        let name = self.device_name(dev).or_else(|| {
            let cleaned = crate::util::sanitize(product);
            if cleaned.is_empty() {
                None
            } else {
                Some(cleaned)
            }
        })?;
        let cleaned = clean_name(&name);
        let name = if cleaned.is_empty() { name } else { cleaned };
        let transport = if bluetooth {
            Transport::Bluetooth
        } else {
            Transport::UsbReceiver
        };
        Some(Device {
            key: format!("hidpp:{:016X}:{}", path_key, dev),
            name: name.clone(),
            kind: classify(&name, "", ""),
            transport,
            percent,
            charging,
            source: Source::Hidpp,
        })
    }
}

fn is_bluetooth_path(path: &str) -> bool {
    let lower = path.to_lowercase();
    lower.contains("bth") || lower.contains("bluetooth")
}

fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

/// Rough Li-Po discharge curve used when a device reports voltage only.
fn voltage_to_percent(voltage: u16) -> Option<u8> {
    if !(3000..=4500).contains(&voltage) {
        return None;
    }
    const CURVE: &[(u16, u8)] = &[
        (3300, 0),
        (3450, 3),
        (3550, 8),
        (3650, 18),
        (3700, 30),
        (3750, 45),
        (3800, 58),
        (3850, 68),
        (3900, 76),
        (3950, 83),
        (4000, 89),
        (4050, 94),
        (4150, 100),
    ];
    let mut previous = CURVE[0];
    for &(mv, pct) in CURVE.iter() {
        if voltage <= mv {
            if mv == previous.0 {
                return Some(pct);
            }
            let span = (mv - previous.0) as f32;
            let ratio = (voltage as f32 - previous.0 as f32) / span;
            let value = previous.1 as f32 + ratio * (pct as f32 - previous.1 as f32);
            return Some(value.round().clamp(0.0, 100.0) as u8);
        }
        previous = (mv, pct);
    }
    Some(100)
}

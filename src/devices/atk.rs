//! Backend 2b: ATK / VXE NearLink mice behind the "NK mouse NANO dongle".
//!
//! The 373B:1216 receiver (and the 373B:124C cable) exposes a vendor
//! collection with usage page 0xFF05 / usage 0x0001. The paired mouse answers
//! 64-byte frames: report id 0x08 in byte 0, a checksum in byte 1, magic 0x72
//! in byte 2, the command in byte 6 and the payload in byte 7.
//!
//! cmd 0x07 returns the battery percent, cmd 0x0F returns the charging flag
//! (1 = charging). The frame checksum is the low byte of the sum of bytes
//! 2..63 and lives in byte 1. Reads and writes are asynchronous, and the
//! dongle only answers on the collection it was asked on. A sleeping mouse
//! answers nothing at all, so the caller keeps the last reading.

use std::time::{Duration, Instant};

use windows::core::PCWSTR;
use windows::Win32::Foundation::*;
use windows::Win32::Storage::FileSystem::{ReadFile, WriteFile};
use windows::Win32::System::Threading::{CreateEventW, ResetEvent, WaitForSingleObject};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};

use super::hidwin::{self, HidInfo};
use super::{classify, clean_name, Device, Source, Transport};

const ATK_VID: u16 = 0x373B;
const NK_DONGLE: u16 = 0x1216;
const NK_CABLE: u16 = 0x124C;

const CMD_LEVEL: u8 = 0x07;
const CMD_CHARGING: u8 = 0x0F;

/// WIN32 error 997 (ERROR_IO_PENDING), after `win32_code` strips the HRESULT.
const ERROR_IO_PENDING_CODE: u32 = 997;

pub fn scan(out: &mut Vec<Device>) {
    let all = hidwin::interfaces();
    crate::util::diag_log(&format!("atk: {} interfaces", all.len()));
    for info in all {
        if !is_nk(&info) {
            continue;
        }
        crate::util::diag_log(&format!("atk: match {}", info.path));
        if let Some(device) = unsafe { probe(&info) } {
            out.push(device);
        }
    }
}

fn is_nk(info: &HidInfo) -> bool {
    info.vid == ATK_VID
        && (info.pid == NK_DONGLE || info.pid == NK_CABLE)
        && info.usage_page == 0xFF05
        && info.usage == 0x0001
        && info.output_len >= 64
        && info.input_len >= 8
}

struct Dev {
    handle: HANDLE,
    event: HANDLE,
    overlapped: OVERLAPPED,
}

impl Drop for Dev {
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

impl Dev {
    fn new(info: &HidInfo) -> Option<Dev> {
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
            Some(Dev {
                handle,
                event,
                overlapped,
            })
        }
    }

    unsafe fn reset(&mut self) {
        self.overlapped.Internal = 0;
        self.overlapped.InternalHigh = 0;
        let _ = ResetEvent(self.event);
    }

    unsafe fn wait(&mut self, timeout_ms: u32) -> Option<u32> {
        if WaitForSingleObject(self.event, timeout_ms) != WAIT_OBJECT_0 {
            let _ = CancelIoEx(self.handle, Some(&self.overlapped));
            let _ = WaitForSingleObject(self.event, 60);
            let mut n = 0u32;
            let _ = GetOverlappedResult(self.handle, &self.overlapped, &mut n, BOOL(0));
            return None;
        }
        let mut n = 0u32;
        GetOverlappedResult(self.handle, &self.overlapped, &mut n, BOOL(0)).ok()?;
        Some(n)
    }

    unsafe fn send(&mut self, report: &[u8]) -> bool {
        self.reset();
        let mut written = 0u32;
        match WriteFile(
            self.handle,
            Some(report),
            Some(&mut written),
            Some(&mut self.overlapped),
        ) {
            Ok(()) => {
                crate::util::diag_log("atk: write immediate");
                true
            }
            Err(error) if win32_code(&error) == ERROR_IO_PENDING_CODE => {
                crate::util::diag_log("atk: write pending, waiting");
                let done = self.wait(900).is_some();
                crate::util::diag_log(&format!("atk: write wait done={done}"));
                done
            }
            Err(error) => {
                crate::util::diag_log(&format!("atk: write err {error}"));
                false
            }
        }
    }

    unsafe fn recv(&mut self, timeout_ms: u32, buf: &mut [u8]) -> Option<usize> {
        self.reset();
        let mut read = 0u32;
        crate::util::diag_log(&format!("atk: read start timeout={timeout_ms}"));
        match ReadFile(
            self.handle,
            Some(&mut buf[..64]),
            Some(&mut read),
            Some(&mut self.overlapped),
        ) {
            Ok(()) => {
                crate::util::diag_log(&format!("atk: read immediate {read}"));
                Some(read as usize)
            }
            Err(error) if win32_code(&error) == ERROR_IO_PENDING_CODE => {
                let got = self.wait(timeout_ms);
                crate::util::diag_log(&format!("atk: read wait -> {:?}", got));
                got.map(|n| n as usize)
            }
            Err(error) => {
                crate::util::diag_log(&format!("atk: read err {error}"));
                None
            }
        }
    }

    unsafe fn query(&mut self, cmd: u8) -> Option<u8> {
        let mut req = [0u8; 64];
        req[0] = 0x08;
        req[2] = 0x72;
        req[3] = 0x02;
        req[5] = 0x01;
        req[6] = cmd;
        req[7] = 0x01;
        let sum: u32 = req[2..].iter().map(|&b| b as u32).sum();
        req[1] = (sum & 0xFF) as u8;
        if !self.send(&req) {
            return None;
        }
        let deadline = Instant::now() + Duration::from_millis(900);
        let mut buf = [0u8; 64];
        loop {
            let now = Instant::now();
            if now >= deadline {
                return None;
            }
            let left = (deadline - now).as_millis().max(1) as u32;
            let n = self.recv(left, &mut buf)?;
            if n < 8 {
                continue;
            }
            if buf[0] != 0x08 || buf[1] != 0x72 || buf[5] != cmd {
                continue;
            }
            if buf[2] == 0xFF {
                return None;
            }
            return Some(buf[7]);
        }
    }
}

unsafe fn probe(info: &HidInfo) -> Option<Device> {
    crate::util::diag_log("atk: probe open");
    let mut dev = Dev::new(info)?;
    crate::util::diag_log("atk: probe opened, query level");
    let level = dev.query(CMD_LEVEL)?;
    crate::util::diag_log(&format!("atk: level {:?}", level));
    if !(1..=100).contains(&level) {
        return None;
    }
    let wired = info.pid == NK_CABLE;
    let charging = wired || dev.query(CMD_CHARGING) == Some(1);

    let product = crate::util::sanitize(&info.product);
    let base = if product.is_empty() || product.to_lowercase().contains("dongle") {
        "ATK / VXE NK mouse".to_string()
    } else {
        product
    };
    let cleaned = clean_name(&base);
    let name = if cleaned.is_empty() { base } else { cleaned };

    Some(Device {
        key: format!("atknk:{:016X}", fnv1a(&info.path)),
        kind: classify(&name, "", ""),
        transport: if wired {
            Transport::Usb
        } else {
            Transport::NearLink
        },
        name,
        percent: Some(level),
        charging,
        source: Source::Atk,
    })
}

fn fnv1a(text: &str) -> u64 {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in text.bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100_0000_01b3);
    }
    hash
}

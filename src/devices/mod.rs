//! Wireless device discovery and the merged device model.

pub mod atk;
pub mod cfgmgr;
pub mod hidbat;
pub mod hidpp;
pub mod hidwin;

use std::time::Instant;

use crate::config::Config;
use crate::util::{fingerprint, sanitize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum DeviceKind {
    Mouse,
    Keyboard,
    Headset,
    Other,
}

impl DeviceKind {
    pub fn label(self) -> &'static str {
        match self {
            DeviceKind::Mouse => "Mouse",
            DeviceKind::Keyboard => "Keyboard",
            DeviceKind::Headset => "Headphones",
            DeviceKind::Other => "Wireless device",
        }
    }

    pub fn allowed(self, cfg: &Config) -> bool {
        match self {
            DeviceKind::Mouse => cfg.show_mouse,
            DeviceKind::Keyboard => cfg.show_keyboard,
            DeviceKind::Headset => cfg.show_audio,
            DeviceKind::Other => cfg.show_other,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Transport {
    Bluetooth,
    BluetoothLe,
    UsbReceiver,
    NearLink,
    Usb,
    Unknown,
}

impl Transport {
    pub fn label(self) -> &'static str {
        match self {
            Transport::Bluetooth => "Bluetooth",
            Transport::BluetoothLe => "Bluetooth LE",
            Transport::UsbReceiver => "2.4 GHz receiver",
            Transport::NearLink => "NearLink dongle",
            Transport::Usb => "USB",
            Transport::Unknown => "Wireless",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Source {
    HidBattery,
    DeviceProperty,
    Hidpp,
    Atk,
}

#[derive(Clone, Debug)]
pub struct Device {
    pub key: String,
    pub name: String,
    pub kind: DeviceKind,
    pub transport: Transport,
    pub percent: Option<u8>,
    pub charging: bool,
    pub source: Source,
}

const AUDIO_HINTS: &[&str] = &[
    "headset",
    "headphone",
    "earbud",
    "earbuds",
    "buds",
    "airpods",
    "speaker",
    "soundbar",
    "sound bar",
    "wh-1000",
    "wh-",
    "wf-",
    "quietcomfort",
    "momentum",
    "arctis",
    "virtuoso",
    "cloud ii",
    "cloud alpha",
    "blackshark",
    "airpods max",
    "1more",
    "bose",
    "jabra",
    "hyperx",
    "head-set",
    "hd 4",
    "hd 5",
    "hd 6",
];

const MOUSE_HINTS: &[&str] = &[
    "mouse",
    "mice",
    "trackball",
    "trackpad",
    "touchpad",
    "mx master",
    "mx anywhere",
    "mx ergo",
    "lift",
    "m185",
    "m220",
    "m240",
    "m330",
    "m350",
    "m510",
    "m590",
    "m650",
    "m720",
    "g102",
    "g203",
    "g304",
    "g305",
    "g403",
    "g502",
    "g603",
    "g604",
    "g703",
    "g903",
    "g pro wireless",
    "g pro x superlight",
    "superlight",
    "deathadder",
    "basilisk",
    "orochi",
    "lancehead",
    "harpoon",
    "viper",
    "naga",
    "model o",
    "model d",
    "aerox",
    "sensei",
    "rival",
    "mx518",
    "m65",
];

const KEYBOARD_HINTS: &[&str] = &[
    "keyboard",
    "keypad",
    "k380",
    "k400",
    "k480",
    "k600",
    "k780",
    "k800",
    "mx keys",
    "mx mechanical",
    "craft",
    "g213",
    "g413",
    "g513",
    "g610",
    "g613",
    "g713",
    "g715",
    "g815",
    "g915",
    "blackwidow",
    "huntsman",
    "keychron",
    "nuphy",
    "wooting",
    "anne pro",
    "ducky",
    "ergodox",
];

/// Drop vendor/transport noise so two backends name the same device alike.
pub fn clean_name(raw: &str) -> String {
    let mut s = sanitize(raw);
    // Strip Windows' composite suffixes, longest first.
    const SUFFIXES: &[&str] = &[
        " hands-free hf audio",
        " hands-free ag audio",
        " hands-free ag",
        " hands-free",
        " headphones",
        " headset",
        " avrcp transport",
        " a2dp snk",
        " a2dp source",
        " a2dp sink",
        " bluetooth device",
        " wireless mouse",
        " wireless keyboard",
        " (rfcomm channel)",
        " (rfcomm protocol tdi)",
        " (personal area network)",
        " generic bluetooth radio",
        " bluetooth",
    ];
    let lower = s.to_lowercase();
    for suf in SUFFIXES {
        if lower.ends_with(suf) && lower.len() > suf.len() + 1 {
            let cut = s.len() - suf.len();
            s.truncate(cut);
            break;
        }
    }
    // A trailing parenthesised transport tag such as "(Bluetooth)" or "(2.4 GHz)".
    if let Some(idx) = s.rfind('(') {
        if s.ends_with(')') {
            let inner = &s[idx..];
            let lower_inner = inner.to_lowercase();
            if lower_inner.contains("bluetooth")
                || lower_inner.contains("2.4")
                || lower_inner.contains("rfcomm")
                || lower_inner.contains("wireless")
                || lower_inner.contains("usb")
            {
                s.truncate(idx);
            }
        }
    }
    s.trim_matches(|c: char| c == ' ' || c == '-' || c == '_')
        .to_string()
}

/// Best effort classification from the display name, device class and instance id.
pub fn classify(name: &str, class: &str, instance: &str) -> DeviceKind {
    let n = name.to_lowercase();
    let c = class.to_lowercase();
    let i = instance.to_lowercase();

    if AUDIO_HINTS.iter().any(|h| n.contains(h))
        || c.contains("audio")
        || c.contains("media")
        || i.contains("hands-free")
        || i.contains("a2dp")
        || i.contains("avrcp")
    {
        return DeviceKind::Headset;
    }
    if MOUSE_HINTS.iter().any(|h| n.contains(h))
        || c == "mouse"
        || i.contains("hid_device_system_mouse")
    {
        return DeviceKind::Mouse;
    }
    if KEYBOARD_HINTS.iter().any(|h| n.contains(h))
        || c == "keyboard"
        || c == "hidclass"
        || i.contains("hid_device_system_keyboard")
    {
        return DeviceKind::Keyboard;
    }
    DeviceKind::Other
}

/// Names that belong to an adapter, a service node or a battery class rather than
/// to an actual peripheral.
pub fn is_noise(name: &str, class: &str, instance: &str) -> bool {
    let n = name.to_lowercase();
    let c = class.to_lowercase();
    let i = instance.to_lowercase();
    if n.is_empty() || n.len() < 2 {
        return true;
    }
    if c == "battery" || c == "system" || c == "volume" || c == "volume_snapshot" {
        return true;
    }
    const NOISE: &[&str] = &[
        "microsoft acpi",
        "microsoft bluetooth",
        "bluetooth adapter",
        "bluetooth radio",
        "bluetooth enumerator",
        "generic bluetooth radio",
        "bluetooth device (personal area network)",
        "bluetooth device (rfcomm",
        "bluetooth link",
        "microsoft bluetooth le enumerator",
        "root hub",
        "usb composite device",
        "usb input device",
        "hid-compliant",
        "hid-compliant consumer control device",
        "enumerator",
        "service",
        "protocol tdi",
        "pan network adapter",
    ];
    if NOISE.iter().any(|x| n.contains(x)) {
        return true;
    }
    if i.contains("&col02") || i.contains("&col03") || i.contains("&col04") {
        // Secondary HID collections of a compound device.
        return true;
    }
    false
}

/// Run every backend and merge the results.
pub fn scan() -> Vec<Device> {
    let mut out: Vec<Device> = Vec::new();
    cfgmgr::scan(&mut out);
    hidbat::scan(&mut out);
    hidpp::scan(&mut out);
    atk::scan(&mut out);
    dedupe(&mut out);
    if std::env::var_os("WBM_DEMO").is_some() {
        demo(&mut out);
    } else {
        hold_previous(&mut out);
    }
    out
}

/// How long a device keeps its last reading after it stops answering.
///
/// Wireless mice and keyboards sleep within minutes of the last input and stop
/// answering battery queries until they are moved again. Dropping them on the
/// first silent poll would empty the tray for most of the day, so the last
/// reading is held for a while instead.
const HOLD_SECONDS: u64 = 30 * 60;

struct Held {
    device: Device,
    seen: Instant,
}

static HELD: std::sync::OnceLock<std::sync::Mutex<Vec<Held>>> = std::sync::OnceLock::new();

fn hold_previous(out: &mut Vec<Device>) {
    let cache = HELD.get_or_init(|| std::sync::Mutex::new(Vec::new()));
    let Ok(mut held) = cache.lock() else {
        return;
    };
    let now = Instant::now();
    held.retain(|h| now.duration_since(h.seen).as_secs() < HOLD_SECONDS);

    for device in out.iter() {
        match held.iter_mut().find(|h| h.device.key == device.key) {
            Some(h) => {
                h.device = device.clone();
                h.seen = now;
            }
            None => held.push(Held {
                device: device.clone(),
                seen: now,
            }),
        }
    }

    for h in held.iter() {
        if h.device.percent.is_none() {
            continue;
        }
        let same_name = h.device.name.len() >= 5
            && out
                .iter()
                .any(|d| fingerprint(&d.name) == fingerprint(&h.device.name));
        if !same_name && !out.iter().any(|d| d.key == h.device.key) {
            out.push(h.device.clone());
        }
    }
    out.sort_by(|a, b| b.percent.cmp(&a.percent).then_with(|| a.name.cmp(&b.name)));
}

/// Sample rows for screenshots and UI work when no real hardware is attached.
fn demo(out: &mut Vec<Device>) {
    let rows = [
        (
            "Headphones · WH-1000XM4",
            DeviceKind::Headset,
            Transport::Bluetooth,
            Some(30u8),
            false,
        ),
        (
            "Mouse · Wireless Mouse",
            DeviceKind::Mouse,
            Transport::UsbReceiver,
            Some(93),
            false,
        ),
        (
            "Keyboard · Wireless Keyboard",
            DeviceKind::Keyboard,
            Transport::BluetoothLe,
            Some(55),
            true,
        ),
    ];
    for (name, kind, transport, percent, charging) in rows {
        out.push(Device {
            key: format!("demo:{}", name),
            name: name.to_string(),
            kind,
            transport,
            percent,
            charging,
            source: Source::HidBattery,
        });
    }
}

fn dedupe(out: &mut Vec<Device>) {
    // Higher priority sources win when the same physical device shows up twice.
    out.sort_by_key(|d| std::cmp::Reverse(d.source));
    let mut kept: Vec<Device> = Vec::with_capacity(out.len());
    for d in out.drain(..) {
        let fp = fingerprint(&d.name);
        let mut merged = false;
        for k in kept.iter_mut() {
            let same_key = k.key == d.key;
            let same_name = fp.len() >= 5 && fingerprint(&k.name) == fp;
            if same_key || same_name {
                if d.percent.is_some() && k.percent.is_none() {
                    *k = d.clone();
                } else if k.transport == Transport::Unknown && d.transport != Transport::Unknown {
                    k.transport = d.transport;
                }
                merged = true;
                break;
            }
        }
        if !merged {
            kept.push(d);
        }
    }
    kept.sort_by(|a, b| b.percent.cmp(&a.percent).then_with(|| a.name.cmp(&b.name)));
    *out = kept;
}

/// Read a DEVPROPKEY from a devnode into a raw buffer.
pub(crate) unsafe fn devnode_prop(
    devinst: u32,
    key: &windows::Win32::Devices::Properties::DEVPROPKEY,
) -> Option<(windows::Win32::Devices::Properties::DEVPROPTYPE, Vec<u8>)> {
    use windows::Win32::Devices::DeviceAndDriverInstallation::*;
    use windows::Win32::Devices::Properties::DEVPROPTYPE;

    let mut kind = DEVPROPTYPE(0);
    let mut size = 0u32;
    let rc = CM_Get_DevNode_PropertyW(devinst, key, &mut kind, None, &mut size, 0);
    if rc != CR_SUCCESS || size == 0 || size > 8192 {
        return None;
    }
    let mut buf = vec![0u8; size as usize];
    let rc = CM_Get_DevNode_PropertyW(
        devinst,
        key,
        &mut kind,
        Some(buf.as_mut_ptr()),
        &mut size,
        0,
    );
    if rc != CR_SUCCESS {
        return None;
    }
    buf.truncate(size as usize);
    Some((kind, buf))
}

/// Interpret a device property buffer as a string.
pub(crate) fn prop_string(buf: &[u8]) -> String {
    let words: Vec<u16> = buf
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    crate::util::from_wide(&words)
}

/// Interpret a device property buffer as a battery percentage.
pub(crate) fn battery_from_bytes(buf: &[u8]) -> Option<u8> {
    match buf.len() {
        1 => {
            let v = buf[0];
            if v <= 100 {
                Some(v)
            } else {
                None
            }
        }
        2 => {
            let v = u16::from_le_bytes([buf[0], buf[1]]);
            if v <= 100 {
                Some(v as u8)
            } else {
                None
            }
        }
        4 => {
            let v = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
            if v <= 100 {
                Some(v as u8)
            } else {
                None
            }
        }
        _ => None,
    }
}

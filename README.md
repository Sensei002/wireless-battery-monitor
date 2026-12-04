# Wireless Battery Monitor

[![CI](https://github.com/Sensei002/wireless-battery-monitor/actions/workflows/ci.yml/badge.svg)](https://github.com/Sensei002/wireless-battery-monitor/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Sensei002/wireless-battery-monitor?include_prereleases)](https://github.com/Sensei002/wireless-battery-monitor/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Size](https://img.shields.io/badge/exe-%3C1%20MB-brightgreen)](https://github.com/Sensei002/wireless-battery-monitor/releases)

A tiny, fully native Rust tray app for Windows that shows the battery level of your
wireless mice, keyboards and headphones in the notification area.

![Panel with three wireless devices](docs/panel.png)

* No Electron, no WebView, no runtime to install: one small `.exe` built directly
  against Win32 and GDI+.
* One notification-area icon per device (or a single summary icon) whose shape
  matches the device type: mouse, keyboard, headphones, or generic wireless.
* Left-click the icon for a compact dark flyout; right-click for settings,
  icon style, per-device visibility, auto refresh, start with Windows and exit.
* Renders like the Windows 11 tray: device glyph with the battery percentage
  underneath and a tooltip such as `Mouse · Wireless Mouse — 93%`.
* Low-battery toast notifications (threshold configurable, default 15%).

## Battery sources

The app scans four independent backends and merges what it finds:

| Source | What it reads | Typical devices |
| ------ | ------------- | --------------- |
| Device properties (CfgMgr32) | The `DEVPKEY_Bluetooth_BatteryLevel` device property, including the Hands-Free child node of headsets | Bluetooth LE / Classic mice, keyboards and headphones |
| HID battery usage page | HID report ids on usage page `0x06`, usage `0x20` (battery strength), read from input and feature reports | Mice, keyboards and headsets with a HID battery descriptor |
| Logitech HID++ 2.0 | Features `0x1000` (percentage + status), `0x1001` (voltage) and `0x0005` (device name), addressing paired slots 1..6 or the `0xFF` broadcast used by Lightspeed receivers | Logitech mice, keyboards and headsets with a Unifying/Bolt/Lightspeed receiver or Bluetooth |
| ATK / VXE NearLink (`373B:1216`, `373B:124C`) | 64-byte vendor frames (report `0x08`, magic `0x72`, checksum) on usage page `0xFF05`: command `0x07` for the percentage, `0x0F` for the charging flag | VXE R1 NK and other ATK NearLink mice on the NK NANO dongle or its USB cable |

2.4 GHz dongles are supported through the HID, HID++ and NearLink backends when
the receiver exposes battery data; the app never guesses a percentage.

> **Wireless mice sleep.** Their dongles stop answering while the mouse is idle,
> so the app keeps showing the last reading for up to 30 minutes until the mouse
> is moved again. If no reading has ever been received the panel says so instead
> of inventing values.
>
> **Honest limitation:** receivers that expose neither a standard battery usage
> nor a known vendor protocol publish no battery data anywhere in Windows, so no
> software can read them. Bluetooth, Logitech HID++ and ATK NearLink devices are
> supported.

## Install

Requirements: Windows 10 or 11, 64-bit.

1. Download `wireless-battery-monitor-0.1.5-setup.exe` from the
   [latest release](https://github.com/Sensei002/wireless-battery-monitor/releases/latest).
2. Run it. The installer is per-machine and installs to
   `C:\Program Files\Wireless Battery Monitor` (this is the system-wide
   location Windows reserves for 64-bit applications).
3. Optionally tick *Start with Windows* during setup. The app itself can toggle
   the same setting later.

A portable `wireless-battery-monitor.exe` is attached to the release as well:
copy it anywhere and run it.

Uninstall through *Settings → Apps → Installed apps → Wireless Battery Monitor*
or the Start menu uninstaller.

## Usage

| Action | Result |
| ------ | ------ |
| Left-click a tray icon | Open or close the device panel |
| Double-click | Same as left-click |
| Right-click | Context menu: device list, Settings, Check now, icon style, one icon per device, Start with Windows, About, Exit |
| `Esc` or click elsewhere | Close the panel |

The icons live in the notification area; Windows may put them in the overflow
flyout (`^`). Open the flyout and drag an icon onto the taskbar to pin it.

### Settings

* **Tray icon** – `Device + %` draws the mouse/keyboard/headphones shape with
  the percentage underneath; `Number only` draws just the percentage, coloured
  by level.
* **Show a separate icon for each device** – off shows a single summary icon
  for the device with the lowest charge.
* **Show level for** – filter which device classes get icons.
* **Check batteries every** – 10 s, 30 s, 1 min, 2 min, 5 min or 15 min.
* **Warn me when a device drops below** – 5%, 10%, 15%, 20%, 25% or 30%.
* **Start with Windows** – writes `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.

### Configuration file

Settings are stored as a small INI file at
`%APPDATA%\WirelessBatteryMonitor\settings.ini`:

```ini
poll_seconds=60
icon_style=glyph
individual_icons=1
show_mouse=1
show_keyboard=1
show_audio=1
show_other=1
low_battery_alert=1
low_battery_threshold=15
```

`icon_style` is `glyph` (device shape) or `number` (percentage). The file is
rewritten by the app whenever settings change; edit it while the app is closed.

## Troubleshooting

**No devices found.** Run the app with `--dump` from a console
(`wireless-battery-monitor.exe --dump`) and inspect
`%TEMP%\wbm-dump.txt`. It lists every present device node with its battery
property, every HID interface, and per-backend hit counts, so you can see
whether Windows exposes any battery data for the device at all.

**Preview the UI without hardware.** Start the app with the environment
variable `WBM_DEMO=1` to inject three example devices (headphones, mouse,
keyboard) into the panel and the tray.

**Logitech device not detected.** HID++ battery access needs the vendor HID
collection to be present and readable. A sleeping mouse only answers after it is
moved. Turning the device off and on, or re-pairing the receiver with Logitech
Options/Onboard Memory Manager, usually restores it. The app ignores
non-Logitech vendor collections on purpose.

**Headphones report 0%.** Some Bluetooth headsets only expose the battery on
their Hands-Free (AG) child node, and only while that profile is connected.
Connect the headset as a call/audio device once and press *Check again now*.

## Build from source

```powershell
rustup default stable
cargo build --release
```

Icon, version resource and manifest are embedded by `build.rs` with
`winresource`, so the build needs `rc.exe` (MSVC toolchain) or `windres`
(MinGW toolchain). The release profile is tuned for size (`opt-level = "z"`,
LTO, one codegen unit, `panic = "abort"`, stripped).

Regenerate the application icon after editing `tools/make_icon.ps1`:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File tools\make_icon.ps1
```

### Size budget

Both artifacts must stay under **1 MB**: the executable and the installer.
CI builds the MSVC release, then fails the job if either file exceeds
1,000,000 bytes. Current executable size is roughly 430 KB.

### Project layout

```text
src/main.rs              application entry point and message loop
src/app.rs               application state, tray synchronisation, menus
src/panel.rs             layered, rounded device flyout
src/settings.rs          settings window
src/icon.rs              GDI+ rendering of tray icons
src/gp.rs                thin GDI+ helpers
src/theme.rs             colours, DPI helpers, dark mode
src/config.rs            INI settings
src/devices/mod.rs       device model, merge and scan driver
src/devices/cfgmgr.rs    device property backend
src/devices/hidbat.rs    HID battery usage-page backend
src/devices/hidpp.rs     Logitech HID++ 2.0 backend
src/devices/hidwin.rs    HID enumeration and handle helpers
installer/wbm.nsi        NSIS installer script
```

## License

MIT. See [LICENSE](LICENSE).

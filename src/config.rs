//! Settings persistence.
//!
//! A tiny key=value file keeps the binary small: no serde, no toml.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IconStyle {
    Glyph,
    Number,
}

impl IconStyle {
    pub fn key(self) -> &'static str {
        match self {
            IconStyle::Glyph => "glyph",
            IconStyle::Number => "number",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            IconStyle::Glyph => "Device icon",
            IconStyle::Number => "Battery percentage",
        }
    }

    fn parse(s: &str) -> Self {
        match s.trim().to_ascii_lowercase().as_str() {
            "number" => IconStyle::Number,
            _ => IconStyle::Glyph,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Config {
    pub poll_seconds: u32,
    pub icon_style: IconStyle,
    pub individual_icons: bool,
    pub show_mouse: bool,
    pub show_keyboard: bool,
    pub show_audio: bool,
    pub show_other: bool,
    pub low_battery_alert: bool,
    pub low_battery_threshold: u32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            poll_seconds: 60,
            icon_style: IconStyle::Glyph,
            individual_icons: true,
            show_mouse: true,
            show_keyboard: true,
            show_audio: true,
            show_other: true,
            low_battery_alert: true,
            low_battery_threshold: 15,
        }
    }
}

fn bool_value(s: &str) -> bool {
    matches!(
        s.trim().to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

impl Config {
    pub fn dir() -> PathBuf {
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".to_string());
        PathBuf::from(base).join("WirelessBatteryMonitor")
    }

    pub fn path() -> PathBuf {
        Self::dir().join("settings.ini")
    }

    pub fn load() -> Self {
        let mut cfg = Self::default();
        if let Ok(text) = std::fs::read_to_string(Self::path()) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') || line.starts_with('[') {
                    continue;
                }
                let Some((k, v)) = line.split_once('=') else {
                    continue;
                };
                match k.trim() {
                    "poll_seconds" => {
                        if let Ok(n) = v.trim().parse::<u32>() {
                            cfg.poll_seconds = n.clamp(10, 3600);
                        }
                    }
                    "icon_style" => cfg.icon_style = IconStyle::parse(v),
                    "individual_icons" => cfg.individual_icons = bool_value(v),
                    "show_mouse" => cfg.show_mouse = bool_value(v),
                    "show_keyboard" => cfg.show_keyboard = bool_value(v),
                    "show_audio" => cfg.show_audio = bool_value(v),
                    "show_other" => cfg.show_other = bool_value(v),
                    "low_battery_alert" => cfg.low_battery_alert = bool_value(v),
                    "low_battery_threshold" => {
                        if let Ok(n) = v.trim().parse::<u32>() {
                            cfg.low_battery_threshold = n.clamp(1, 99);
                        }
                    }
                    _ => {}
                }
            }
        }
        cfg
    }

    pub fn save(&self) -> std::io::Result<()> {
        std::fs::create_dir_all(Self::dir())?;
        let mut text = String::from("# Wireless Battery Monitor settings\n");
        text.push_str(&format!("poll_seconds={}\n", self.poll_seconds));
        text.push_str(&format!("icon_style={}\n", self.icon_style.key()));
        text.push_str(&format!(
            "individual_icons={}\n",
            self.individual_icons as u8
        ));
        text.push_str(&format!("show_mouse={}\n", self.show_mouse as u8));
        text.push_str(&format!("show_keyboard={}\n", self.show_keyboard as u8));
        text.push_str(&format!("show_audio={}\n", self.show_audio as u8));
        text.push_str(&format!("show_other={}\n", self.show_other as u8));
        text.push_str(&format!(
            "low_battery_alert={}\n",
            self.low_battery_alert as u8
        ));
        text.push_str(&format!(
            "low_battery_threshold={}\n",
            self.low_battery_threshold
        ));
        std::fs::write(Self::path(), text)
    }
}

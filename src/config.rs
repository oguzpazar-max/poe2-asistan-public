//! Kalıcı kullanıcı ayarları (`oq_config.json`):
//! Widget konumları, OCR uyarı eşiği, ses, mini-map zoom/ölçek/yakalama modu ve lig.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct HotkeyConfig {
    pub pob_trade: String,
    pub price_check: String,
    pub overlay_toggle: String,
    pub ocr_test: String,
    pub quit_app: String,
    pub macro_hideout: String,
    pub macro_remaining: String,
    pub macro_oos: String,
}

impl Default for HotkeyConfig {
    fn default() -> Self {
        Self {
            pob_trade: "F10".to_string(),
            price_check: "Ctrl+D".to_string(),
            overlay_toggle: "Alt+O".to_string(),
            ocr_test: "F9".to_string(),
            quit_app: "F12".to_string(),
            macro_hideout: "F5".to_string(),
            macro_remaining: "F6".to_string(),
            macro_oos: "F7".to_string(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    pub alert_threshold_pct: i32,
    pub sound_enabled: bool,
    pub league: String,
    pub language: String,
    pub auto_min_80: bool,
    pub client_log_path: String,
    pub minimap_scale: u8,
    pub minimap_zoom: u8,
    pub minimap_capture_mode: u8,
    pub campaign_pos: Option<(i32, i32)>,
    pub minimap_pos: Option<(i32, i32)>,
    pub pob_pos: Option<(i32, i32)>,
    pub hotkeys: HotkeyConfig,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            alert_threshold_pct: 40,
            sound_enabled: true,
            league: "Conquerors of Wraeclast".to_string(),
            language: "tr".to_string(),
            auto_min_80: true,
            client_log_path: String::new(),
            minimap_scale: 1,
            minimap_zoom: 1,
            minimap_capture_mode: 1,
            campaign_pos: None,
            minimap_pos: None,
            pob_pos: None,
            hotkeys: HotkeyConfig::default(),
        }
    }
}

pub fn config_path() -> PathBuf {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            return dir.join("oq_config.json");
        }
    }
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join("oq_config.json")
}

pub fn load_config() -> AppConfig {
    let p = config_path();
    let Ok(txt) = std::fs::read_to_string(&p) else {
        return AppConfig::default();
    };
    serde_json::from_str(&txt).unwrap_or_default()
}

pub fn save_config(cfg: &AppConfig) {
    if let Ok(json) = serde_json::to_string_pretty(cfg) {
        let _ = std::fs::write(config_path(), json);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_roundtrip_defaults() {
        let cfg = AppConfig {
            alert_threshold_pct: 35,
            sound_enabled: false,
            minimap_pos: Some((120, 40)),
            ..AppConfig::default()
        };
        let s = serde_json::to_string(&cfg).unwrap();
        let back: AppConfig = serde_json::from_str(&s).unwrap();
        assert_eq!(back.alert_threshold_pct, 35);
        assert!(!back.sound_enabled);
        assert_eq!(back.minimap_pos, Some((120, 40)));
    }
}

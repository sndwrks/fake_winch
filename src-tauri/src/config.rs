//! Settings persistence: JSON in the platform config dir
//! (~/Library/Application Support/fake_winch on macOS).

use crate::models::AppSettings;
use log::warn;
use std::fs;
use std::path::PathBuf;

fn settings_path() -> Option<PathBuf> {
    Some(dirs::config_dir()?.join("fake_winch").join("settings.json"))
}

pub fn load_settings() -> AppSettings {
    let Some(path) = settings_path() else {
        return AppSettings::default();
    };
    match fs::read_to_string(&path) {
        Ok(json) => serde_json::from_str(&json).unwrap_or_else(|e| {
            warn!("settings file unreadable ({e}); using defaults");
            AppSettings::default()
        }),
        Err(_) => AppSettings::default(), // first run
    }
}

pub fn save_settings(settings: &AppSettings) {
    let Some(path) = settings_path() else {
        warn!("no config dir; settings not persisted");
        return;
    };
    let result = (|| -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let json = serde_json::to_string_pretty(settings).expect("settings serialize");
        fs::write(&path, json)
    })();
    if let Err(e) = result {
        warn!("failed to save settings to {}: {e}", path.display());
    }
}

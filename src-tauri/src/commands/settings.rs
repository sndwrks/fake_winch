use crate::config;
use crate::models::{AppSettings, NetworkInterface};
use crate::state::AppState;

use tauri::State;

#[tauri::command]
pub fn get_settings(state: State<AppState>) -> Result<AppSettings, String> {
    let settings = state.settings.lock().map_err(|e| e.to_string())?;
    Ok(settings.clone())
}

#[tauri::command]
pub fn set_data_rate(state: State<AppState>, rate_hz: u16) -> Result<(), String> {
    if !(1..=250).contains(&rate_hz) {
        return Err("Rate must be 1–250 Hz".to_string());
    }
    let mut settings = state.settings.lock().map_err(|e| e.to_string())?;
    settings.data_rate_hz = rate_hz;
    config::save_settings(&settings);
    Ok(())
}

#[tauri::command]
pub fn set_interface(state: State<AppState>, ip: Option<String>) -> Result<(), String> {
    if let Some(ref ip) = ip {
        ip.parse::<std::net::Ipv4Addr>()
            .map_err(|e| format!("invalid interface ip: {e}"))?;
    }
    let mut settings = state.settings.lock().map_err(|e| e.to_string())?;
    settings.interface_ip = ip;
    config::save_settings(&settings);
    Ok(())
}

#[tauri::command]
pub fn list_interfaces() -> Result<Vec<NetworkInterface>, String> {
    let mut interfaces: Vec<NetworkInterface> = if_addrs::get_if_addrs()
        .map_err(|e| format!("failed to list interfaces: {e}"))?
        .into_iter()
        .filter(|iface| iface.ip().is_ipv4())
        .map(|iface| NetworkInterface {
            ip: iface.ip().to_string(),
            name: iface.name,
        })
        .collect();
    interfaces.sort_by(|a, b| a.name.cmp(&b.name));
    interfaces.dedup_by(|a, b| a.ip == b.ip);
    Ok(interfaces)
}

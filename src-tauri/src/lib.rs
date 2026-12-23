mod client_engine;
mod commands;
mod config;
mod models;
mod motion;
mod psn;
mod server_engine;
mod state;

use log::info;
use state::AppState;
use tauri::Manager;
use tauri_plugin_log::{RotationStrategy, Target, TargetKind, TimezoneStrategy};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                // No Webview target: nothing in the frontend consumes log
                // events, and high-rate emits leak (tauri-apps/tauri#12724).
                .targets([
                    Target::new(TargetKind::Stdout),
                    Target::new(TargetKind::LogDir { file_name: None }),
                ])
                .max_file_size(5_000_000)
                .rotation_strategy(RotationStrategy::KeepOne)
                .timezone_strategy(TimezoneStrategy::UseLocal)
                .level(log::LevelFilter::Info)
                .build(),
        )
        .manage(AppState::new(config::load_settings()))
        .invoke_handler(tauri::generate_handler![
            commands::server::start_server,
            commands::server::stop_server,
            commands::server::get_server_status,
            commands::server::get_server_config,
            commands::server::get_live_positions,
            commands::server::get_track_guides,
            commands::server::update_trackers,
            commands::server::set_tracker_position,
            commands::server::set_system_name,
            commands::client::start_client,
            commands::client::stop_client,
            commands::client::get_client_status,
            commands::client::get_client_snapshot,
            commands::client::get_recent_packets,
            commands::settings::get_settings,
            commands::settings::set_data_rate,
            commands::settings::set_interface,
            commands::settings::list_interfaces,
            commands::window::open_inspector_window,
        ])
        .setup(|_app| {
            info!("fake_winch starting");
            Ok(())
        })
        .on_window_event(|window, event| {
            // Only the main window closing shuts the engines down; secondary
            // windows (the packet inspector) can come and go freely.
            if window.label() != "main" {
                return;
            }
            if let tauri::WindowEvent::CloseRequested { .. } = event {
                let app = window.app_handle();
                let state: tauri::State<AppState> = app.state();
                for engine in [&state.server, &state.client] {
                    if let Ok(mut guard) = engine.lock() {
                        if let Some(handle) = guard.take() {
                            handle.cancel_token.cancel();
                        }
                    }
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

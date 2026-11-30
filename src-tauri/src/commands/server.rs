use crate::config;
use crate::models::{LiveTracker, ServerConfig, ServerStatus, TrackGuide, TrackerConfig};
use crate::server_engine;
use crate::state::{AppState, EngineHandle};

use log::info;
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;

/// UI sanity cap — frames split across multiple UDP packets as needed.
const MAX_TRACKERS: usize = 100;

fn emit_status(app: &AppHandle, running: bool, error: Option<String>) {
    let _ = app.emit("server-status", ServerStatus { running, error });
}

/// Mutate settings under the lock, then persist to disk.
fn with_settings<T>(
    state: &State<'_, AppState>,
    mutate: impl FnOnce(&mut crate::models::AppSettings) -> T,
) -> Result<T, String> {
    let mut settings = state.settings.lock().map_err(|e| e.to_string())?;
    let result = mutate(&mut settings);
    config::save_settings(&settings);
    Ok(result)
}

#[tauri::command]
pub async fn start_server(state: State<'_, AppState>, app: AppHandle) -> Result<(), String> {
    {
        let server = state.server.lock().map_err(|e| e.to_string())?;
        if server.is_some() {
            return Err("Server is already running".to_string());
        }
    }

    let token = CancellationToken::new();
    server_engine::start(state.live_positions.clone(), state.settings.clone(), token.clone())
        .await?;

    {
        let mut server = state.server.lock().map_err(|e| e.to_string())?;
        *server = Some(EngineHandle {
            cancel_token: token,
        });
    }
    emit_status(&app, true, None);
    Ok(())
}

#[tauri::command]
pub fn stop_server(state: State<AppState>, app: AppHandle) -> Result<(), String> {
    info!("Stopping PSN server");
    let mut server = state.server.lock().map_err(|e| e.to_string())?;
    if let Some(handle) = server.take() {
        handle.cancel_token.cancel();
    }
    if let Ok(mut live) = state.live_positions.lock() {
        live.clear();
    }
    emit_status(&app, false, None);
    Ok(())
}

/// Latest computed tracker positions; the UI polls this at ~30 Hz while the
/// server runs. (Polling instead of events: tauri-apps/tauri#12724.)
#[tauri::command]
pub fn get_live_positions(state: State<AppState>) -> Result<Vec<LiveTracker>, String> {
    let live = state.live_positions.lock().map_err(|e| e.to_string())?;
    Ok(live.clone())
}

/// The reference paths the configured trackers trace, for the plot to draw.
/// Config-derived, so it is meaningful only for trackers this app is sending:
/// empty while the server is stopped, so the client plot never draws a track
/// over unrelated remote sources. Changes only when the config or running
/// state does, so the UI polls it slowly.
#[tauri::command]
pub fn get_track_guides(state: State<AppState>) -> Result<Vec<TrackGuide>, String> {
    let running = {
        let server = state.server.lock().map_err(|e| e.to_string())?;
        server.is_some()
    };
    if !running {
        return Ok(Vec::new());
    }
    let settings = state.settings.lock().map_err(|e| e.to_string())?;
    Ok(settings
        .server
        .trackers
        .iter()
        .filter_map(|tracker| {
            crate::motion::reported_track(tracker).map(|(kind, points)| TrackGuide {
                id: tracker.id,
                name: tracker.name.clone(),
                kind,
                points,
            })
        })
        .collect())
}

#[tauri::command]
pub fn get_server_status(state: State<AppState>) -> Result<ServerStatus, String> {
    let server = state.server.lock().map_err(|e| e.to_string())?;
    Ok(ServerStatus {
        running: server.is_some(),
        error: None,
    })
}

#[tauri::command]
pub fn get_server_config(state: State<AppState>) -> Result<ServerConfig, String> {
    let settings = state.settings.lock().map_err(|e| e.to_string())?;
    Ok(settings.server.clone())
}

#[tauri::command]
pub fn update_trackers(
    state: State<AppState>,
    trackers: Vec<TrackerConfig>,
) -> Result<(), String> {
    if trackers.len() > MAX_TRACKERS {
        return Err(format!("Tracker limit is {MAX_TRACKERS}"));
    }
    let mut seen = std::collections::HashSet::new();
    for tracker in &trackers {
        if !seen.insert(tracker.id) {
            return Err(format!("Duplicate tracker id {}", tracker.id));
        }
        if tracker.motion.has_non_finite_linear_params() {
            return Err(format!(
                "Tracker \"{}\" (id {}): linear start, end and speed must be finite numbers",
                tracker.name, tracker.id
            ));
        }
    }
    with_settings(&state, |s| s.server.trackers = trackers)
}

/// Hot path for slider drags: update one tracker's base position without
/// replacing the whole list. (Persisted too — writes are tiny.)
#[tauri::command]
pub fn set_tracker_position(
    state: State<AppState>,
    id: u16,
    position: [f32; 3],
) -> Result<(), String> {
    with_settings(&state, |s| {
        let tracker = s
            .server
            .trackers
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| format!("No tracker with id {id}"))?;
        tracker.position = position;
        Ok(())
    })?
}

#[tauri::command]
pub fn set_system_name(state: State<AppState>, name: String) -> Result<(), String> {
    with_settings(&state, |s| s.server.system_name = name)
}

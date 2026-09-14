use crate::client_engine;
use crate::models::{ClientSnapshot, ClientStatus, PacketRecord};
use crate::psn;
use crate::state::{AppState, EngineHandle};

use log::info;
use std::time::Instant;
use tauri::{AppHandle, Emitter, State};
use tokio_util::sync::CancellationToken;

fn emit_status(app: &AppHandle, running: bool, error: Option<String>) {
    let _ = app.emit("client-status", ClientStatus { running, error });
}

#[tauri::command]
pub async fn start_client(state: State<'_, AppState>, app: AppHandle) -> Result<(), String> {
    {
        let client = state.client.lock().map_err(|e| e.to_string())?;
        if client.is_some() {
            return Err("Client is already running".to_string());
        }
    }

    let interface_ip = {
        let settings = state.settings.lock().map_err(|e| e.to_string())?;
        match &settings.interface_ip {
            Some(ip) => Some(
                ip.parse::<std::net::Ipv4Addr>()
                    .map_err(|e| format!("bad interface ip: {e}"))?,
            ),
            None => None,
        }
    };

    let token = CancellationToken::new();
    client_engine::start(
        state.client_snapshot.clone(),
        interface_ip,
        state.packet_log.clone(),
        token.clone(),
    )
    .await?;

    {
        let mut client = state.client.lock().map_err(|e| e.to_string())?;
        *client = Some(EngineHandle {
            cancel_token: token,
        });
    }
    emit_status(&app, true, None);
    Ok(())
}

#[tauri::command]
pub fn stop_client(state: State<AppState>, app: AppHandle) -> Result<(), String> {
    info!("Stopping PSN client");
    let mut client = state.client.lock().map_err(|e| e.to_string())?;
    if let Some(handle) = client.take() {
        handle.cancel_token.cancel();
    }
    if let Ok(mut snapshot) = state.client_snapshot.lock() {
        *snapshot = None;
    }
    emit_status(&app, false, None);
    Ok(())
}

/// Latest coalesced snapshot; the UI polls this at ~30 Hz while the client
/// runs. (Polling instead of events: tauri-apps/tauri#12724.)
#[tauri::command]
pub fn get_client_snapshot(state: State<AppState>) -> Result<Option<ClientSnapshot>, String> {
    let snapshot = state.client_snapshot.lock().map_err(|e| e.to_string())?;
    Ok(snapshot.clone())
}

#[tauri::command]
pub fn get_client_status(state: State<AppState>) -> Result<ClientStatus, String> {
    let client = state.client.lock().map_err(|e| e.to_string())?;
    Ok(ClientStatus {
        running: client.is_some(),
        error: None,
    })
}

fn hex_rows(bytes: &[u8]) -> Vec<String> {
    bytes
        .chunks(16)
        .enumerate()
        .map(|(row, chunk)| {
            let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
            format!("{:04x}  {}", row * 16, hex.join(" "))
        })
        .collect()
}

/// Most-recent-first packet capture for the inspector (poll-based).
#[tauri::command]
pub fn get_recent_packets(state: State<AppState>, limit: usize) -> Result<Vec<PacketRecord>, String> {
    let log = state.packet_log.lock().map_err(|e| e.to_string())?;
    let now = Instant::now();
    Ok(log
        .iter()
        .rev()
        .take(limit.min(crate::state::PACKET_LOG_CAPACITY))
        .map(|packet| {
            let tree = psn::decode::decode_tree(&packet.bytes).ok();
            let root = match tree.as_ref() {
                Some(node) => node.name.clone(),
                None => "undecodable".to_string(),
            };
            PacketRecord {
                seq: packet.seq,
                src_addr: packet.src.clone(),
                age_ms: now.duration_since(packet.received).as_millis() as u64,
                size: packet.bytes.len(),
                root,
                hex: hex_rows(&packet.bytes),
                tree,
            }
        })
        .collect())
}

use crate::models::{AppSettings, ClientSnapshot, LiveTracker};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tokio_util::sync::CancellationToken;

pub struct EngineHandle {
    pub cancel_token: CancellationToken,
}

/// A received packet retained for the inspector.
pub struct RawPacket {
    pub bytes: Vec<u8>,
    pub src: String,
    pub received: Instant,
}

pub const PACKET_LOG_CAPACITY: usize = 50;

pub type PacketLog = Arc<Mutex<VecDeque<RawPacket>>>;

/// Latest server tracker positions, overwritten in place by the engine and
/// polled by the UI. (Polling via invoke instead of emitting events: high-rate
/// emits leak webview memory — tauri-apps/tauri#12724.)
pub type LivePositions = Arc<Mutex<Vec<LiveTracker>>>;

/// Latest client snapshot, same overwrite-and-poll pattern.
pub type ClientSnapshotSlot = Arc<Mutex<Option<ClientSnapshot>>>;

pub struct AppState {
    pub server: Mutex<Option<EngineHandle>>,
    pub client: Mutex<Option<EngineHandle>>,
    pub settings: Arc<Mutex<AppSettings>>,
    pub packet_log: PacketLog,
    pub live_positions: LivePositions,
    pub client_snapshot: ClientSnapshotSlot,
}

impl AppState {
    pub fn new(settings: AppSettings) -> Self {
        Self {
            server: Mutex::new(None),
            client: Mutex::new(None),
            settings: Arc::new(Mutex::new(settings)),
            packet_log: Arc::new(Mutex::new(VecDeque::with_capacity(PACKET_LOG_CAPACITY))),
            live_positions: Arc::new(Mutex::new(Vec::new())),
            client_snapshot: Arc::new(Mutex::new(None)),
        }
    }
}

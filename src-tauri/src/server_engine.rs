//! PSN server (transmitter): DATA at the configured rate / INFO at 1 Hz over
//! UDP multicast.

use crate::models::{AppSettings, LiveTracker};
use crate::motion::{compute_motion, compute_ori, is_transmitting};
use crate::psn::{self, encode, TrackerWire};
use crate::state::LivePositions;

use log::{info, warn};
use socket2::{Domain, Protocol, Socket, Type};
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio_util::sync::CancellationToken;

/// UI live-position refresh rate (writes into the polled slot).
const UI_RATE_HZ: u64 = 30;

fn bind_send_socket(interface_ip: Option<Ipv4Addr>) -> Result<UdpSocket, String> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| format!("failed to create send socket: {e}"))?;
    let addr: SocketAddr = SocketAddr::from(([0, 0, 0, 0], 0));
    socket
        .bind(&addr.into())
        .map_err(|e| format!("failed to bind send socket: {e}"))?;
    if let Some(ip) = interface_ip {
        socket
            .set_multicast_if_v4(&ip)
            .map_err(|e| format!("failed to select interface {ip}: {e}"))?;
    }
    socket
        .set_multicast_ttl_v4(1)
        .map_err(|e| format!("failed to set multicast TTL: {e}"))?;
    // Loopback so a client on this machine (including our own) sees the packets.
    socket
        .set_multicast_loop_v4(true)
        .map_err(|e| format!("failed to set multicast loopback: {e}"))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("failed to set nonblocking: {e}"))?;
    UdpSocket::from_std(socket.into()).map_err(|e| format!("failed to convert socket: {e}"))
}

/// Must be called from within Tauri's async runtime (an async command).
pub async fn start(
    live_positions: LivePositions,
    settings: Arc<Mutex<AppSettings>>,
    token: CancellationToken,
) -> Result<(), String> {
    // Rate and interface are read once at start; changes apply on restart.
    let (data_rate_hz, interface_ip) = {
        let s = settings.lock().map_err(|e| e.to_string())?;
        let iface = match &s.interface_ip {
            Some(ip) => Some(ip.parse::<Ipv4Addr>().map_err(|e| format!("bad interface ip: {e}"))?),
            None => None,
        };
        (s.data_rate_hz.clamp(1, 250) as u64, iface)
    };

    let socket = bind_send_socket(interface_ip)?;
    let tick_interval = Duration::from_micros(1_000_000 / data_rate_hz);
    let ui_interval = Duration::from_micros(1_000_000 / UI_RATE_HZ);

    let dest = format!("{}:{}", psn::DEFAULT_MULTICAST_ADDR, psn::DEFAULT_PORT);
    info!("PSN server transmitting to {dest} at {data_rate_hz} Hz");

    tauri::async_runtime::spawn(async move {
        let start = Instant::now();
        let mut interval = tokio::time::interval(tick_interval);
        interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
        let mut tick: u64 = 0;
        let mut frame_id: u8 = 0;
        let mut next_ui_at = Duration::ZERO;

        loop {
            tokio::select! {
                _ = token.cancelled() => {
                    info!("PSN server stopped");
                    if let Ok(mut slot) = live_positions.lock() {
                        slot.clear();
                    }
                    break;
                }
                _ = interval.tick() => {
                    let elapsed = start.elapsed();
                    let t = elapsed.as_secs_f32();
                    let timestamp_us = elapsed.as_micros() as u64;

                    let (system_name, trackers) = {
                        let s = match settings.lock() {
                            Ok(guard) => guard,
                            Err(e) => {
                                warn!("settings mutex poisoned: {e}");
                                break;
                            }
                        };
                        (s.server.system_name.clone(), s.server.trackers.clone())
                    };

                    // All live positions for the UI; only transmitting trackers
                    // (not in a dropout window) go on the wire.
                    let mut ui_positions = Vec::with_capacity(trackers.len());
                    let mut wires = Vec::with_capacity(trackers.len());
                    let mut names: Vec<(u16, &str)> = Vec::with_capacity(trackers.len());
                    for tracker in &trackers {
                        let k = compute_motion(tracker, t);
                        ui_positions.push(LiveTracker { id: tracker.id, position: k.pos });
                        if !is_transmitting(tracker.dropout, t) {
                            continue;
                        }
                        wires.push(TrackerWire {
                            id: tracker.id,
                            pos: k.pos,
                            speed: k.vel,
                            status: tracker.validity,
                            timestamp_us,
                            ori: compute_ori(tracker, t, k.vel),
                            accel: Some(k.accel),
                            trgtpos: k.target,
                        });
                        names.push((tracker.id, tracker.name.as_str()));
                    }

                    for packet in encode::encode_data_packets(timestamp_us, frame_id, &wires) {
                        if let Err(e) = socket.send_to(&packet, &dest).await {
                            warn!("PSN data send failed: {e}");
                        }
                    }

                    // INFO at 1 Hz
                    if tick % data_rate_hz == 0 {
                        for packet in
                            encode::encode_info_packets(timestamp_us, frame_id, &system_name, &names)
                        {
                            if let Err(e) = socket.send_to(&packet, &dest).await {
                                warn!("PSN info send failed: {e}");
                            }
                        }
                    }

                    // Live positions for the UI poll at ~30 Hz, gated on
                    // elapsed wall time rather than a tick count. `tick` only
                    // advances on *processed* ticks (MissedTickBehavior::Skip
                    // drops the rest), and a decimation derived from the
                    // configured rate collapses to 1 below 30 Hz — which
                    // pinned the "30 Hz" slot to data_rate_hz at low rates and
                    // let it sag below 30 Hz whenever the loop fell behind.
                    if elapsed >= next_ui_at {
                        next_ui_at = elapsed + ui_interval;
                        if let Ok(mut slot) = live_positions.lock() {
                            *slot = ui_positions;
                        }
                    }

                    frame_id = frame_id.wrapping_add(1);
                    tick += 1;
                }
            }
        }
    });

    Ok(())
}

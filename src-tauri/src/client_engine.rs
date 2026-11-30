//! PSN client (receiver): joins the multicast group and coalesces INFO + DATA
//! packets into snapshots emitted to the UI at ~30 Hz.

use crate::models::{ClientSnapshot, SourceSnapshot, TrackerData};
use crate::psn::{self, decode::PsnPacket};
use crate::state::{next_packet_seq, ClientSnapshotSlot, PacketLog, RawPacket, PACKET_LOG_CAPACITY};

use log::{info, warn};
use socket2::{Domain, Protocol, Socket, Type};
use std::collections::HashMap;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};
use tokio::net::UdpSocket;
use tokio_util::sync::CancellationToken;

const SNAPSHOT_INTERVAL: Duration = Duration::from_millis(33);

/// Trackers unseen for this long are dropped, along with sources that have no
/// trackers left and have gone silent — otherwise the maps grow forever.
const STALE_TTL: Duration = Duration::from_secs(60);

struct TrackerEntry {
    name: Option<String>,
    position: [f32; 3],
    speed: Option<[f32; 3]>,
    ori: Option<[f32; 3]>,
    accel: Option<[f32; 3]>,
    trgtpos: Option<[f32; 3]>,
    status: Option<f32>,
    timestamp_us: u64,
    last_seen: Instant,
}

impl TrackerEntry {
    fn new(now: Instant) -> Self {
        Self {
            name: None,
            position: [0.0; 3],
            speed: None,
            ori: None,
            accel: None,
            trgtpos: None,
            status: None,
            timestamp_us: 0,
            last_seen: now,
        }
    }
}

/// Per-sender state — multiple PSN servers can share the multicast group, and
/// their tracker ids are only unique per server.
struct SourceState {
    system_name: Option<String>,
    packet_count: u32,
    packets_per_sec: u32,
    last_packet: Instant,
    trackers: HashMap<u16, TrackerEntry>,
}

impl SourceState {
    fn new(now: Instant) -> Self {
        Self {
            system_name: None,
            packet_count: 0,
            packets_per_sec: 0,
            last_packet: now,
            trackers: HashMap::new(),
        }
    }
}

fn bind_multicast_socket(interface_ip: Option<Ipv4Addr>) -> Result<UdpSocket, String> {
    let socket = Socket::new(Domain::IPV4, Type::DGRAM, Some(Protocol::UDP))
        .map_err(|e| format!("failed to create socket: {e}"))?;
    socket
        .set_reuse_address(true)
        .map_err(|e| format!("failed to set SO_REUSEADDR: {e}"))?;
    // macOS needs SO_REUSEPORT for several PSN listeners to share :56565.
    #[cfg(unix)]
    socket
        .set_reuse_port(true)
        .map_err(|e| format!("failed to set SO_REUSEPORT: {e}"))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("failed to set nonblocking: {e}"))?;
    let addr: SocketAddr = SocketAddr::from(([0, 0, 0, 0], psn::DEFAULT_PORT));
    socket
        .bind(&addr.into())
        .map_err(|e| format!("failed to bind :{}: {e}", psn::DEFAULT_PORT))?;
    let group: Ipv4Addr = psn::DEFAULT_MULTICAST_ADDR
        .parse()
        .expect("valid multicast address");
    socket
        .join_multicast_v4(&group, &interface_ip.unwrap_or(Ipv4Addr::UNSPECIFIED))
        .map_err(|e| format!("failed to join multicast group: {e}"))?;
    UdpSocket::from_std(socket.into()).map_err(|e| format!("failed to convert socket: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::psn::decode::{decode_packet, PsnPacket};
    use crate::psn::encode::encode_data_packets;
    use crate::psn::TrackerWire;

    /// End-to-end socket loopback: a real multicast send must arrive on a real
    /// :56565 multicast listener on this machine and decode back intact.
    ///
    /// Ignored by default — it needs working IPv4 multicast loopback on a real
    /// interface, which hosted CI runners (macOS/Windows especially) don't
    /// provide. Run locally with `cargo test -- --ignored`.
    #[ignore = "requires multicast loopback; run locally with --ignored"]
    #[tokio::test]
    async fn multicast_loopback_roundtrip() {
        let receiver = bind_multicast_socket(None).expect("bind multicast listener");

        let sender = UdpSocket::bind("0.0.0.0:0").await.expect("bind sender");
        sender.set_multicast_ttl_v4(1).expect("ttl");
        sender.set_multicast_loop_v4(true).expect("loopback");

        let tracker = TrackerWire::basic(3, [1.0, 2.0, 3.0], [0.0, -0.5, 0.0], 1.0, 777);
        let packet = encode_data_packets(777, 1, &[tracker]).remove(0);
        let dest = format!("{}:{}", psn::DEFAULT_MULTICAST_ADDR, psn::DEFAULT_PORT);

        // Datagrams can race the group join; retry a few sends with a short
        // receive timeout each.
        let mut buf = [0u8; 2048];
        let mut received = None;
        for _ in 0..10 {
            sender.send_to(&packet, &dest).await.expect("send");
            match tokio::time::timeout(Duration::from_millis(300), receiver.recv_from(&mut buf))
                .await
            {
                Ok(Ok((len, _))) => {
                    received = Some(len);
                    break;
                }
                _ => continue,
            }
        }
        let len = received.expect("no multicast packet received on loopback");

        match decode_packet(&buf[..len]).expect("decode") {
            PsnPacket::Data { header, trackers } => {
                assert_eq!(header.timestamp_us, 777);
                assert_eq!(trackers.len(), 1);
                assert_eq!(trackers[0].id, 3);
                assert_eq!(trackers[0].pos, Some([1.0, 2.0, 3.0]));
            }
            _ => panic!("expected data packet"),
        }
    }
}

/// Must be called from within Tauri's async runtime (an async command):
/// `UdpSocket::from_std` and task spawning both need the tokio reactor.
pub async fn start(
    snapshot_slot: ClientSnapshotSlot,
    interface_ip: Option<Ipv4Addr>,
    packet_log: PacketLog,
    token: CancellationToken,
) -> Result<(), String> {
    let socket = bind_multicast_socket(interface_ip)?;
    info!(
        "PSN client listening on {}:{}",
        psn::DEFAULT_MULTICAST_ADDR,
        psn::DEFAULT_PORT
    );

    tauri::async_runtime::spawn(async move {
        let mut buf = [0u8; 2048];
        let mut sources: HashMap<IpAddr, SourceState> = HashMap::new();

        let mut snapshot_interval = tokio::time::interval(SNAPSHOT_INTERVAL);
        snapshot_interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);

        let mut window_start = Instant::now();

        loop {
            tokio::select! {
                _ = token.cancelled() => {
                    info!("PSN client stopped");
                    if let Ok(mut slot) = snapshot_slot.lock() {
                        *slot = None;
                    }
                    break;
                }
                received = socket.recv_from(&mut buf) => {
                    let (len, src) = match received {
                        Ok(ok) => ok,
                        Err(e) => {
                            warn!("PSN receive failed: {e}");
                            continue;
                        }
                    };
                    let now = Instant::now();
                    let source = sources.entry(src.ip()).or_insert_with(|| SourceState::new(now));
                    source.packet_count += 1;
                    source.last_packet = now;
                    if let Ok(mut log) = packet_log.lock() {
                        if log.len() == PACKET_LOG_CAPACITY {
                            log.pop_front();
                        }
                        log.push_back(RawPacket {
                            seq: next_packet_seq(),
                            bytes: buf[..len].to_vec(),
                            src: src.to_string(),
                            received: Instant::now(),
                        });
                    }
                    match psn::decode::decode_packet(&buf[..len]) {
                        Ok(PsnPacket::Data { header, trackers: updates }) => {
                            let now = Instant::now();
                            for update in updates {
                                let entry = source
                                    .trackers
                                    .entry(update.id)
                                    .or_insert_with(|| TrackerEntry::new(now));
                                if let Some(pos) = update.pos {
                                    entry.position = pos;
                                }
                                if update.speed.is_some() {
                                    entry.speed = update.speed;
                                }
                                if update.ori.is_some() {
                                    entry.ori = update.ori;
                                }
                                if update.accel.is_some() {
                                    entry.accel = update.accel;
                                }
                                if update.trgtpos.is_some() {
                                    entry.trgtpos = update.trgtpos;
                                }
                                if update.status.is_some() {
                                    entry.status = update.status;
                                }
                                entry.timestamp_us =
                                    update.timestamp_us.unwrap_or(header.timestamp_us);
                                entry.last_seen = now;
                            }
                        }
                        Ok(PsnPacket::Info { system_name: name, tracker_names, .. }) => {
                            if name.is_some() {
                                source.system_name = name;
                            }
                            let now = Instant::now();
                            for (id, tracker_name) in tracker_names {
                                let entry = source
                                    .trackers
                                    .entry(id)
                                    .or_insert_with(|| TrackerEntry::new(now));
                                entry.name = Some(tracker_name);
                            }
                        }
                        Err(e) => {
                            warn!("undecodable PSN packet from {src} ({len} bytes): {e}");
                        }
                    }
                }
                _ = snapshot_interval.tick() => {
                    let elapsed = window_start.elapsed();
                    if elapsed >= Duration::from_secs(1) {
                        let now = Instant::now();
                        for source in sources.values_mut() {
                            source.packets_per_sec =
                                (source.packet_count as f64 / elapsed.as_secs_f64()).round() as u32;
                            source.packet_count = 0;
                            source
                                .trackers
                                .retain(|_, entry| now.duration_since(entry.last_seen) < STALE_TTL);
                        }
                        sources.retain(|_, source| {
                            !source.trackers.is_empty()
                                || now.duration_since(source.last_packet) < STALE_TTL
                        });
                        window_start = now;
                    }

                    let now = Instant::now();
                    let mut snapshot_sources: Vec<SourceSnapshot> = sources
                        .iter()
                        .map(|(addr, source)| {
                            let mut trackers: Vec<TrackerData> = source
                                .trackers
                                .iter()
                                .map(|(id, entry)| TrackerData {
                                    id: *id,
                                    name: entry.name.clone(),
                                    position: entry.position,
                                    speed: entry.speed,
                                    ori: entry.ori,
                                    accel: entry.accel,
                                    trgtpos: entry.trgtpos,
                                    status: entry.status,
                                    timestamp_us: entry.timestamp_us,
                                    last_seen_ms:
                                        now.duration_since(entry.last_seen).as_millis() as u64,
                                })
                                .collect();
                            trackers.sort_by_key(|t| t.id);
                            SourceSnapshot {
                                addr: addr.to_string(),
                                system_name: source.system_name.clone(),
                                packets_per_sec: source.packets_per_sec,
                                trackers,
                            }
                        })
                        .collect();
                    snapshot_sources.sort_by(|a, b| a.addr.cmp(&b.addr));

                    if let Ok(mut slot) = snapshot_slot.lock() {
                        *slot = Some(ClientSnapshot { sources: snapshot_sources });
                    }
                }
            }
        }
    });

    Ok(())
}

//! PSN server (transmitter): DATA at the configured rate / INFO at 1 Hz over
//! UDP multicast.

use crate::models::{AppSettings, LiveTracker, TrackerConfig};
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

/// Steady-rate publish gate for the UI live-position slot, driven by the
/// elapsed time of each processed data tick.
///
/// Guarantees an average of one publish per `interval` regardless of the data
/// rate: deadlines advance by accumulation (never re-anchored on the actual
/// tick time), a tick landing within `tolerance` before a deadline counts as
/// on time so integer-microsecond rounding and jitter can't push a publish to
/// the following tick, and a gate that has fallen more than one interval
/// behind (a stall) resyncs to the current time instead of bursting.
struct UiGate {
    next_at: Duration,
    interval: Duration,
    tolerance: Duration,
}

impl UiGate {
    fn new(interval: Duration, tick_interval: Duration) -> Self {
        Self {
            next_at: Duration::ZERO,
            interval,
            tolerance: tick_interval / 2,
        }
    }

    fn due(&mut self, elapsed: Duration) -> bool {
        if elapsed + self.tolerance < self.next_at {
            return false;
        }
        if elapsed > self.next_at + self.interval {
            self.next_at = elapsed + self.interval;
        } else {
            self.next_at += self.interval;
        }
        true
    }
}

/// One tracker at one tick: its live reading for the UI, and the wire sample
/// when the dropout gate is open (`None` during a blackout, while motion keeps
/// advancing underneath).
fn sample_tracker(
    tracker: &TrackerConfig,
    t: f32,
    timestamp_us: u64,
) -> (LiveTracker, Option<TrackerWire>) {
    let k = compute_motion(tracker, t);
    // The UI carries the gate too: a readout that showed blackout positions as
    // live would contradict every receiver on the network.
    let transmitting = is_transmitting(tracker.dropout, t);
    let live = LiveTracker {
        id: tracker.id,
        position: k.pos,
        transmitting,
    };
    let wire = transmitting.then(|| TrackerWire {
        id: tracker.id,
        pos: k.pos,
        speed: k.vel,
        status: tracker.validity,
        timestamp_us,
        ori: compute_ori(tracker, t, k.vel),
        accel: Some(k.accel),
        trgtpos: k.target,
    });
    (live, wire)
}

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
        let mut ui_gate = UiGate::new(ui_interval, tick_interval);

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
                        let (live, wire) = sample_tracker(tracker, t, timestamp_us);
                        ui_positions.push(live);
                        if let Some(wire) = wire {
                            wires.push(wire);
                            names.push((tracker.id, tracker.name.as_str()));
                        }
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

                    // Live positions for the UI poll: a steady UI_RATE_HZ
                    // whatever the data rate, and no catch-up burst after a
                    // stall (see UiGate).
                    if ui_gate.due(elapsed) {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{Dropout, MotionPattern, OriMode};
    use crate::psn::decode::{decode_packet, PsnPacket};

    fn linear_winch(dropout: Option<Dropout>) -> TrackerConfig {
        TrackerConfig {
            id: 0,
            name: "winch 1".into(),
            position: [0.0, 3.0, 0.0],
            motion: MotionPattern::Linear {
                axis: crate::models::Axis::X,
                start_m: [0.0, 0.0, 0.0],
                end_m: [10.0, 0.0, 0.0],
                speed_mps: 1.0,
            },
            ori: OriMode::FacePath,
            validity: 1.0,
            dropout,
        }
    }

    /// What a receiver displays, per 60 Hz-style sample: each tick goes
    /// through the engine's `sample_tracker`, the wire sample through the real
    /// encode/decode, and the last decoded x position is held across
    /// blackouts the way a receiver holds it. Frames before the first
    /// received sample are omitted.
    fn displayed_series(config: &TrackerConfig, rate_hz: u32, seconds: f32) -> Vec<f32> {
        let mut held: Option<f32> = None;
        let mut series = Vec::new();
        for n in 0..(rate_hz as f32 * seconds) as u32 {
            let t = n as f32 / rate_hz as f32;
            let (_, wire) = sample_tracker(config, t, (t * 1e6) as u64);
            if let Some(wire) = wire {
                let packets = encode::encode_data_packets(0, 0, &[wire]);
                assert_eq!(packets.len(), 1, "one tracker must fit one packet");
                match decode_packet(&packets[0]).expect("decode") {
                    PsnPacket::Data { trackers, .. } => {
                        held = Some(trackers[0].pos.expect("POS present")[0]);
                    }
                    _ => panic!("expected data packet"),
                }
            }
            if let Some(value) = held {
                series.push(value);
            }
        }
        series
    }

    fn extent(series: &[f32]) -> (f32, f32) {
        series
            .iter()
            .fold((f32::INFINITY, f32::NEG_INFINITY), |(lo, hi), v| (lo.min(*v), hi.max(*v)))
    }

    /// A dropout phase-locked to the leg time makes the *displayed* track stop
    /// short of its ends. Each blackout freezes the display at the value it
    /// had when the gate closed, 10*smoothstep(0.8) = 8.96 outbound and
    /// 10*smoothstep(0.2) = 1.04 on the return, for the full 2 s gap, while the
    /// true endpoints are transmitted only briefly after the blackout ends. A
    /// raw min/max of the wire still reads 0..10, so this checks the held
    /// series: the stop short outlasts the visit to the end.
    #[test]
    fn phase_locked_dropout_is_visible_through_the_codec() {
        let locked = linear_winch(Some(Dropout { interval_s: 10.0, duration_s: 2.0 }));
        let series = displayed_series(&locked, 60, 60.0);

        let count = |pred: &dyn Fn(f32) -> bool| series.iter().filter(|v| pred(**v)).count();
        let held_at_896 = count(&|v| (v - 8.96).abs() < 0.05);
        let near_far_end = count(&|v| v >= 9.9);
        let held_at_104 = count(&|v| (v - 1.04).abs() < 0.05);
        let near_near_end = count(&|v| v <= 0.1);

        assert!(
            held_at_896 > near_far_end * 2,
            "8.96 held {held_at_896} frames vs {near_far_end} near the far end"
        );
        assert!(
            held_at_104 > near_near_end * 2,
            "1.04 held {held_at_104} frames vs {near_near_end} near the near end"
        );
    }

    /// With dropout off, the same track displays its full travel.
    #[test]
    fn without_dropout_the_codec_shows_the_whole_track() {
        let clean = linear_winch(None);
        let (min, max) = extent(&displayed_series(&clean, 60, 60.0));
        assert!(min <= 1e-3, "start not displayed: {min}");
        assert!(max >= 10.0 - 1e-3, "end not displayed: {max}");
    }

    /// Inside a blackout the sample reports not-transmitting and puts nothing
    /// on the wire, while the live position keeps advancing.
    #[test]
    fn sample_tracker_blackout_has_no_wire_but_position_advances() {
        let config = linear_winch(Some(Dropout { interval_s: 10.0, duration_s: 2.0 }));
        let (before, wire_before) = sample_tracker(&config, 7.0, 7_000_000);
        assert!(before.transmitting && wire_before.is_some());

        let (a, wire_a) = sample_tracker(&config, 8.5, 8_500_000);
        let (b, wire_b) = sample_tracker(&config, 9.5, 9_500_000);
        for (live, wire) in [(&a, &wire_a), (&b, &wire_b)] {
            assert!(!live.transmitting);
            assert!(wire.is_none());
        }
        assert_ne!(a.position, b.position, "motion must keep advancing");
        assert_ne!(before.position, a.position);
    }

    /// Publish times of a `UiGate` driven by ideal data ticks at `rate_hz`,
    /// with `jitter_us` added alternately +/- to each tick's elapsed time.
    fn gate_publishes(rate_hz: u64, seconds: u64, jitter_us: u64, stall: Option<(u64, u64)>) -> Vec<Duration> {
        let tick_us = 1_000_000 / rate_hz;
        let mut gate = UiGate::new(
            Duration::from_micros(1_000_000 / UI_RATE_HZ),
            Duration::from_micros(tick_us),
        );
        let mut out = Vec::new();
        for n in 0..(rate_hz * seconds) {
            let base = n * tick_us;
            if let Some((from_us, to_us)) = stall {
                if base >= from_us && base < to_us {
                    continue; // ticks skipped while the loop was stalled
                }
            }
            let us = if n % 2 == 0 { base + jitter_us } else { base.saturating_sub(jitter_us) };
            let elapsed = Duration::from_micros(us);
            if gate.due(elapsed) {
                out.push(elapsed);
            }
        }
        out
    }

    #[test]
    fn ui_gate_at_60hz_publishes_every_second_tick() {
        let tick_us = 1_000_000 / 60;
        let times = gate_publishes(60, 10, 0, None);
        assert_eq!(times.len(), 300);
        for pair in times.windows(2) {
            assert_eq!((pair[1] - pair[0]).as_micros() as u64, 2 * tick_us);
        }
    }

    #[test]
    fn ui_gate_holds_30hz_at_other_data_rates() {
        for rate in [100, 120, 250] {
            let n = gate_publishes(rate, 10, 0, None).len();
            assert!((299..=301).contains(&n), "{rate} Hz published {n} in 10 s");
        }
    }

    #[test]
    fn ui_gate_publishes_every_tick_below_ui_rate() {
        assert_eq!(gate_publishes(20, 10, 0, None).len(), 200);
    }

    #[test]
    fn ui_gate_survives_jitter() {
        let n = gate_publishes(60, 10, 1_000, None).len();
        assert!((298..=302).contains(&n), "published {n} in 10 s with jitter");
    }

    #[test]
    fn ui_gate_does_not_burst_after_a_stall() {
        let times = gate_publishes(60, 4, 0, Some((1_000_000, 2_000_000)));
        let first_after = times
            .iter()
            .position(|t| *t >= Duration::from_secs(2))
            .expect("publishes after the stall");
        let min_gap = Duration::from_micros(1_000_000 / UI_RATE_HZ)
            - Duration::from_micros(1_000_000 / 60 / 2);
        for pair in times[first_after..].windows(2).take(2) {
            assert!(pair[1] - pair[0] >= min_gap, "burst after stall: {pair:?}");
        }
        // And the publish that follows the stall is immediate, not delayed.
        assert!(times[first_after] - Duration::from_secs(2) < Duration::from_millis(40));
    }
}

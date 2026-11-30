use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    X,
    Y,
    Z,
}

impl Axis {
    pub fn index(self) -> usize {
        match self {
            Axis::X => 0,
            Axis::Y => 1,
            Axis::Z => 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum MotionPattern {
    Manual,
    /// Winch-like bounce along one axis around the base position.
    Sine {
        axis: Axis,
        amplitude_m: f32,
        period_s: f32,
    },
    /// Orbit in the XZ (floor) plane around the base position.
    Circle {
        radius_m: f32,
        period_s: f32,
    },
    /// Independent sine per axis — figure-8s, tilted ovals, 3D lissajous.
    Lissajous {
        freq_hz: [f32; 3],
        amplitude_m: [f32; 3],
        phase_deg: [f32; 3],
    },
    /// Deterministic organic drift inside a box around the base: per-axis sums
    /// of incommensurate sines, phases seeded from the tracker id.
    Wander {
        /// Tempo, roughly Hz of the dominant component (0.01..~2).
        speed: f32,
        extent_m: [f32; 3],
    },
    /// Patrol a polyline at constant speed with smoothstep easing per segment.
    Waypoint {
        points: Vec<[f32; 3]>,
        speed_mps: f32,
        ping_pong: bool,
    },
    /// Harmonic swing below the base (= pivot): θ(t) = θmax·sin(2πt/T).
    /// Azimuth orients the swing plane in XZ (0° = along +x).
    Pendulum {
        length_m: f32,
        max_angle_deg: f32,
        period_s: f32,
        azimuth_deg: f32,
    },
    /// Scenic track: shuttles back and forth along the line from `start_m` to
    /// `end_m`, but reports a single scalar — distance travelled along the
    /// track — on `axis`, the way a track encoder does. The other two axes are
    /// 0 and the base position is ignored; the endpoints only define the travel
    /// length. Smoothstep-eased; `speed_mps` is average speed, peak is 1.5×.
    Linear {
        axis: Axis,
        start_m: [f32; 3],
        end_m: [f32; 3],
        speed_mps: f32,
    },
}

impl MotionPattern {
    /// True for a `Linear` pattern with any non-finite `start_m`, `end_m` or
    /// `speed_mps`. Such values serialize to JSON `null` and make the saved
    /// settings unparseable, so they are rejected before being stored.
    pub fn has_non_finite_linear_params(&self) -> bool {
        match self {
            MotionPattern::Linear { start_m, end_m, speed_mps, .. } => {
                !speed_mps.is_finite()
                    || start_m.iter().chain(end_m.iter()).any(|v| !v.is_finite())
            }
            _ => false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum OriMode {
    None,
    /// Constant axis-angle orientation.
    Fixed { axis: [f32; 3], angle_deg: f32 },
    /// Continuous rotation about one axis.
    Spin { axis: Axis, period_s: f32 },
    /// Yaw about Y to face along the velocity vector.
    FacePath,
}

impl Default for OriMode {
    fn default() -> Self {
        OriMode::None
    }
}

/// Periodic transmission dropout: every `interval_s` the tracker goes silent
/// (omitted from DATA packets) for `duration_s`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Dropout {
    pub interval_s: f32,
    pub duration_s: f32,
}

fn default_validity() -> f32 {
    1.0
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerConfig {
    pub id: u16,
    pub name: String,
    pub position: [f32; 3],
    pub motion: MotionPattern,
    #[serde(default)]
    pub ori: OriMode,
    #[serde(default = "default_validity")]
    pub validity: f32,
    #[serde(default)]
    pub dropout: Option<Dropout>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerConfig {
    pub system_name: String,
    pub trackers: Vec<TrackerConfig>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            system_name: "fake_winch".to_string(),
            trackers: vec![TrackerConfig {
                id: 0,
                name: "winch 1".to_string(),
                position: [0.0, 3.0, 0.0],
                motion: MotionPattern::Sine {
                    axis: Axis::Y,
                    amplitude_m: 2.0,
                    period_s: 4.0,
                },
                ori: OriMode::None,
                validity: 1.0,
                dropout: None,
            }],
        }
    }
}

fn default_data_rate_hz() -> u16 {
    60
}

/// Everything persisted to disk between sessions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    #[serde(default)]
    pub server: ServerConfig,
    /// PSN DATA transmission rate (spec default 60, hardware allows up to 250).
    #[serde(default = "default_data_rate_hz")]
    pub data_rate_hz: u16,
    /// IPv4 of the interface to send/receive multicast on; None = OS default.
    #[serde(default)]
    pub interface_ip: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            server: ServerConfig::default(),
            data_rate_hz: default_data_rate_hz(),
            interface_ip: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NetworkInterface {
    pub name: String,
    pub ip: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerStatus {
    pub running: bool,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientStatus {
    pub running: bool,
    pub error: Option<String>,
}

/// Live computed tracker position, emitted while the server runs.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LiveTracker {
    pub id: u16,
    pub position: [f32; 3],
    /// False while a dropout blackout is suppressing this tracker. The position
    /// keeps advancing — the motion generators are pure functions of time and
    /// don't pause — but nothing is on the wire, so a readout that ignores this
    /// shows a sweep no receiver can see.
    pub transmitting: bool,
}

/// What sort of path a `TrackGuide` draws.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum TrackGuideKind {
    Linear,
    Waypoint,
}

/// A tracker's reported path, for drawing a reference track in the plot.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackGuide {
    pub id: u16,
    pub name: String,
    pub kind: TrackGuideKind,
    /// Polyline in reported space — see `motion::reported_track`.
    pub points: Vec<[f32; 3]>,
}

/// One tracker as accumulated by the client from INFO + DATA packets.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerData {
    pub id: u16,
    pub name: Option<String>,
    pub position: [f32; 3],
    pub speed: Option<[f32; 3]>,
    pub ori: Option<[f32; 3]>,
    pub accel: Option<[f32; 3]>,
    pub trgtpos: Option<[f32; 3]>,
    pub status: Option<f32>,
    /// Tracker timestamp (µs since remote server start); packet timestamp fallback.
    pub timestamp_us: u64,
    /// Milliseconds since this tracker was last seen in a DATA packet.
    pub last_seen_ms: u64,
}

/// One PSN server as seen by the client (multiple can share the group).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceSnapshot {
    pub addr: String,
    pub system_name: Option<String>,
    pub packets_per_sec: u32,
    pub trackers: Vec<TrackerData>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClientSnapshot {
    pub sources: Vec<SourceSnapshot>,
}

/// One captured packet for the inspector: raw hex plus its decoded chunk tree.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PacketRecord {
    /// Stable capture id — see `RawPacket::seq`.
    pub seq: u64,
    pub src_addr: String,
    pub age_ms: u64,
    pub size: usize,
    pub root: String,
    pub hex: Vec<String>,
    pub tree: Option<crate::psn::decode::ChunkNode>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn linear(start_m: [f32; 3], end_m: [f32; 3], speed_mps: f32) -> MotionPattern {
        MotionPattern::Linear { axis: Axis::X, start_m, end_m, speed_mps }
    }

    #[test]
    fn non_finite_linear_params_are_detected() {
        let ok = [0.0, 1.0, 2.0];
        assert!(!linear(ok, ok, 1.0).has_non_finite_linear_params());
        assert!(linear([f32::NAN, 0.0, 0.0], ok, 1.0).has_non_finite_linear_params());
        assert!(linear(ok, [0.0, f32::INFINITY, 0.0], 1.0).has_non_finite_linear_params());
        assert!(linear(ok, [0.0, 0.0, f32::NEG_INFINITY], 1.0).has_non_finite_linear_params());
        assert!(linear(ok, ok, f32::INFINITY).has_non_finite_linear_params());
        assert!(linear(ok, ok, f32::NAN).has_non_finite_linear_params());
        // Scoped to Linear: other patterns are not inspected.
        assert!(!MotionPattern::Manual.has_non_finite_linear_params());
    }
}

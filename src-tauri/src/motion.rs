//! Motion generation: pure functions of elapsed time.
//!
//! Every generator maps (config, t) → position/velocity/acceleration with
//! analytic derivatives — no per-tracker runtime state, which keeps the server
//! tick trivial and everything here unit-testable. Even `Wander` is
//! deterministic: per-axis sums of incommensurate sines with phases hashed
//! from the tracker id.

use crate::models::{Dropout, MotionPattern, OriMode, TrackGuideKind, TrackerConfig};
use std::f32::consts::TAU;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Kinematics {
    pub pos: [f32; 3],
    pub vel: [f32; 3],
    pub accel: [f32; 3],
    /// Where the tracker is heading (waypoint patterns) — becomes TRGTPOS.
    pub target: Option<[f32; 3]>,
}

impl Kinematics {
    fn at_rest(pos: [f32; 3]) -> Self {
        Self {
            pos,
            vel: [0.0; 3],
            accel: [0.0; 3],
            target: None,
        }
    }
}

/// One sinusoid on one axis: returns (offset, d/dt, d²/dt²).
fn sinusoid(amplitude: f32, omega: f32, phase: f32, t: f32) -> (f32, f32, f32) {
    let arg = omega * t + phase;
    (
        amplitude * arg.sin(),
        amplitude * omega * arg.cos(),
        -amplitude * omega * omega * arg.sin(),
    )
}

/// Cheap integer hash → phase in [0, τ). Distinct per (tracker, component).
fn seeded_phase(id: u16, component: u32) -> f32 {
    let mut h = (id as u32).wrapping_mul(0x9E37_79B9) ^ component.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 16;
    h = h.wrapping_mul(0x4508_7DAB);
    h ^= h >> 13;
    (h as f32 / u32::MAX as f32) * TAU
}

/// Wander component frequency ratios — irrational-ish so the path never loops.
const WANDER_RATIOS: [f32; 3] = [1.0, 0.6180, 0.4142];
const WANDER_WEIGHTS: [f32; 3] = [0.55, 0.30, 0.15];

fn smoothstep(p: f32) -> f32 {
    p * p * (3.0 - 2.0 * p)
}

fn smoothstep_derivative(p: f32) -> f32 {
    6.0 * p * (1.0 - p)
}

fn smoothstep_second_derivative(p: f32) -> f32 {
    6.0 - 12.0 * p
}

/// Map travelled distance onto a polyline (wrapping or ping-pong) and return
/// (segment index, progress 0..1 within the segment, direction sign).
fn polyline_param(
    total_lengths: &[f32],
    distance: f32,
    ping_pong: bool,
) -> Option<(usize, f32)> {
    let total: f32 = total_lengths.iter().sum();
    if total <= f32::EPSILON {
        return None;
    }
    let d = if ping_pong {
        // Reflect: 0 → total → 0 → …
        let cycle = distance.rem_euclid(2.0 * total);
        if cycle <= total { cycle } else { 2.0 * total - cycle }
    } else {
        distance.rem_euclid(total)
    };
    let mut acc = 0.0;
    for (i, len) in total_lengths.iter().enumerate() {
        if d <= acc + len || i == total_lengths.len() - 1 {
            let p = if *len <= f32::EPSILON { 0.0 } else { ((d - acc) / len).clamp(0.0, 1.0) };
            return Some((i, p));
        }
        acc += len;
    }
    None
}

pub fn compute_motion(config: &TrackerConfig, t: f32) -> Kinematics {
    let base = config.position;
    match &config.motion {
        MotionPattern::Manual => Kinematics::at_rest(base),

        MotionPattern::Sine {
            axis,
            amplitude_m,
            period_s,
        } => {
            let mut k = Kinematics::at_rest(base);
            if *period_s > f32::EPSILON {
                let (p, v, a) = sinusoid(*amplitude_m, TAU / period_s, 0.0, t);
                let i = axis.index();
                k.pos[i] += p;
                k.vel[i] = v;
                k.accel[i] = a;
            }
            k
        }

        MotionPattern::Circle { radius_m, period_s } => {
            let mut k = Kinematics::at_rest(base);
            if *period_s > f32::EPSILON {
                let omega = TAU / period_s;
                let arg = omega * t;
                k.pos[0] += radius_m * arg.cos();
                k.pos[2] += radius_m * arg.sin();
                k.vel[0] = -radius_m * omega * arg.sin();
                k.vel[2] = radius_m * omega * arg.cos();
                k.accel[0] = -radius_m * omega * omega * arg.cos();
                k.accel[2] = -radius_m * omega * omega * arg.sin();
            }
            k
        }

        MotionPattern::Lissajous {
            freq_hz,
            amplitude_m,
            phase_deg,
        } => {
            let mut k = Kinematics::at_rest(base);
            for i in 0..3 {
                let (p, v, a) = sinusoid(
                    amplitude_m[i],
                    TAU * freq_hz[i],
                    phase_deg[i].to_radians(),
                    t,
                );
                k.pos[i] += p;
                k.vel[i] = v;
                k.accel[i] = a;
            }
            k
        }

        MotionPattern::Wander { speed, extent_m } => {
            let mut k = Kinematics::at_rest(base);
            for i in 0..3 {
                // Half-extent so the sum (weights total 1.0) stays inside the box.
                let half = extent_m[i] / 2.0;
                for (c, (ratio, weight)) in
                    WANDER_RATIOS.iter().zip(WANDER_WEIGHTS.iter()).enumerate()
                {
                    let omega = TAU * speed * ratio;
                    let phase = seeded_phase(config.id, (i * 3 + c) as u32);
                    let (p, v, a) = sinusoid(half * weight, omega, phase, t);
                    k.pos[i] += p;
                    k.vel[i] += v;
                    k.accel[i] += a;
                }
            }
            k
        }

        MotionPattern::Waypoint {
            points,
            speed_mps,
            ping_pong,
        } => {
            if points.is_empty() {
                return Kinematics::at_rest(base);
            }
            if points.len() == 1 {
                return Kinematics::at_rest(points[0]);
            }
            // Segment list: closed loop unless ping-pong.
            let mut segments: Vec<([f32; 3], [f32; 3])> =
                points.windows(2).map(|w| (w[0], w[1])).collect();
            if !ping_pong {
                segments.push((*points.last().unwrap(), points[0]));
            }
            let lengths: Vec<f32> = segments
                .iter()
                .map(|(a, b)| {
                    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
                })
                .collect();
            let Some((seg, p)) = polyline_param(&lengths, speed_mps.max(0.0) * t, *ping_pong)
            else {
                return Kinematics::at_rest(points[0]);
            };
            let (a, b) = segments[seg];
            let len = lengths[seg].max(f32::EPSILON);
            // Smoothstep easing within the segment. Time to cross the segment
            // at the nominal speed:
            let seg_time = len / speed_mps.max(f32::EPSILON);
            let s = smoothstep(p);
            let dp_dt = speed_mps.max(0.0) / len; // d(progress)/dt before easing
            let mut k = Kinematics {
                pos: [0.0; 3],
                vel: [0.0; 3],
                accel: [0.0; 3],
                target: Some(b),
            };
            let _ = seg_time;
            for i in 0..3 {
                let delta = b[i] - a[i];
                k.pos[i] = a[i] + delta * s;
                k.vel[i] = delta * smoothstep_derivative(p) * dp_dt;
                k.accel[i] = delta * smoothstep_second_derivative(p) * dp_dt * dp_dt;
            }
            k
        }

        MotionPattern::Pendulum {
            length_m,
            max_angle_deg,
            period_s,
            azimuth_deg,
        } => {
            let mut k = Kinematics::at_rest(base);
            if *period_s > f32::EPSILON && *length_m > f32::EPSILON {
                let omega = TAU / period_s;
                let theta_max = max_angle_deg.to_radians();
                // Harmonic swing angle and its derivatives.
                let theta = theta_max * (omega * t).sin();
                let theta_dot = theta_max * omega * (omega * t).cos();
                let theta_ddot = -theta_max * omega * omega * (omega * t).sin();

                // In the swing plane: u = horizontal along azimuth, y = down.
                let (sin_t, cos_t) = (theta.sin(), theta.cos());
                let u = length_m * sin_t;
                let y = -length_m * cos_t;
                let u_dot = length_m * cos_t * theta_dot;
                let y_dot = length_m * sin_t * theta_dot;
                let u_ddot = length_m * (cos_t * theta_ddot - sin_t * theta_dot * theta_dot);
                let y_ddot = length_m * (sin_t * theta_ddot + cos_t * theta_dot * theta_dot);

                let az = azimuth_deg.to_radians();
                let (sin_a, cos_a) = (az.sin(), az.cos());
                k.pos[0] += u * cos_a;
                k.pos[1] += y;
                k.pos[2] += u * sin_a;
                k.vel = [u_dot * cos_a, y_dot, u_dot * sin_a];
                k.accel = [u_ddot * cos_a, y_ddot, u_ddot * sin_a];
            }
            k
        }

        MotionPattern::Linear {
            axis,
            start_m,
            end_m,
            speed_mps,
        } => {
            let Some(len) = linear_travel(start_m, end_m, *speed_mps) else {
                return Kinematics::at_rest([0.0; 3]);
            };
            // Triangle-wave progress along the track, smoothstep-eased. The
            // sign of dp_dt flips on the return leg so SPEED points backwards
            // when the track runs back towards its start.
            let leg_time = len / speed_mps;
            let cycle = 2.0 * leg_time;
            let tau = t.rem_euclid(cycle);
            let outbound = tau <= leg_time;
            let p = if outbound {
                tau / leg_time
            } else {
                (cycle - tau) / leg_time
            };
            let dp_dt = if outbound { 1.0 } else { -1.0 } / leg_time;

            let i = axis.index();
            let mut k = Kinematics::at_rest([0.0; 3]);
            k.pos[i] = len * smoothstep(p);
            k.vel[i] = len * smoothstep_derivative(p) * dp_dt;
            k.accel[i] = len * smoothstep_second_derivative(p) * dp_dt * dp_dt;
            let mut target = [0.0; 3];
            target[i] = if outbound { len } else { 0.0 };
            k.target = Some(target);
            k
        }
    }
}

/// Travel length of a `Linear` track (the endpoint distance), or `None` when
/// the config can't move: zero-length, non-positive speed, or any non-finite
/// length/speed. Shared by `compute_motion` and `reported_track` so the drawn
/// guide and the generated motion agree on what counts as degenerate.
fn linear_travel(start_m: &[f32; 3], end_m: &[f32; 3], speed_mps: f32) -> Option<f32> {
    let d = [
        end_m[0] - start_m[0],
        end_m[1] - start_m[1],
        end_m[2] - start_m[2],
    ];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (len.is_finite() && len > f32::EPSILON && speed_mps.is_finite() && speed_mps > 0.0)
        .then_some(len)
}

/// The polyline the tracker's *reported* positions trace, for drawing a
/// reference track in the plot, tagged with the kind of path it is. `None`
/// when the path isn't a polyline.
///
/// `Linear` goes through the same `linear_travel` as `compute_motion`, and
/// `Waypoint` mirrors the segments it walks, so the drawn guide cannot disagree
/// with the motion. Note this is reported space, not config space: `Linear`
/// reports travelled distance on one axis, so its guide runs from the origin to
/// `len` along that axis, not from `start_m` to `end_m`.
pub fn reported_track(config: &TrackerConfig) -> Option<(TrackGuideKind, Vec<[f32; 3]>)> {
    match &config.motion {
        MotionPattern::Linear {
            axis,
            start_m,
            end_m,
            speed_mps,
        } => {
            let len = linear_travel(start_m, end_m, *speed_mps)?;
            let mut far = [0.0; 3];
            far[axis.index()] = len;
            Some((TrackGuideKind::Linear, vec![[0.0; 3], far]))
        }
        MotionPattern::Waypoint {
            points, ping_pong, ..
        } => {
            if points.len() < 2 {
                return None;
            }
            let mut track = points.clone();
            // Same closing segment compute_motion walks when it isn't reflecting.
            if !ping_pong {
                track.push(points[0]);
            }
            Some((TrackGuideKind::Waypoint, track))
        }
        _ => None,
    }
}

/// Axis-angle orientation for the tracker at time t (None = don't transmit ORI).
pub fn compute_ori(config: &TrackerConfig, t: f32, vel: [f32; 3]) -> Option<[f32; 3]> {
    match &config.ori {
        OriMode::None => None,
        OriMode::Fixed { axis, angle_deg } => {
            let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
            if len <= f32::EPSILON {
                return None;
            }
            let angle = angle_deg.to_radians();
            Some([
                axis[0] / len * angle,
                axis[1] / len * angle,
                axis[2] / len * angle,
            ])
        }
        OriMode::Spin { axis, period_s } => {
            if *period_s <= f32::EPSILON {
                return None;
            }
            // Absolute (not cumulative) per spec — wrap the angle.
            let angle = (TAU * t / period_s).rem_euclid(TAU);
            let mut ori = [0.0; 3];
            ori[axis.index()] = angle;
            Some(ori)
        }
        OriMode::FacePath => {
            let speed_xz = (vel[0] * vel[0] + vel[2] * vel[2]).sqrt();
            if speed_xz <= 1e-4 {
                return None; // no meaningful heading while (nearly) still
            }
            // Yaw about +Y facing along the velocity; 0 = facing +z.
            let yaw = vel[0].atan2(vel[2]);
            Some([0.0, yaw, 0.0])
        }
    }
}

/// True while the tracker is transmitting (not inside a dropout window).
/// The dropout occupies the LAST `duration_s` of every `interval_s` cycle.
pub fn is_transmitting(dropout: Option<Dropout>, t: f32) -> bool {
    match dropout {
        None => true,
        Some(d) => {
            if d.interval_s <= f32::EPSILON || d.duration_s <= f32::EPSILON {
                return true;
            }
            let duration = d.duration_s.min(d.interval_s);
            t.rem_euclid(d.interval_s) < d.interval_s - duration
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::Axis;

    fn tracker(motion: MotionPattern) -> TrackerConfig {
        TrackerConfig {
            id: 7,
            name: "t".into(),
            position: [1.0, 2.0, 3.0],
            motion,
            ori: OriMode::None,
            validity: 1.0,
            dropout: None,
        }
    }

    /// Velocity must match the numeric derivative of position, and
    /// acceleration the numeric derivative of velocity. (Differencing velocity
    /// rather than double-differencing position keeps the check well-
    /// conditioned in f32.)
    fn assert_analytic_derivatives(config: &TrackerConfig, times: &[f32]) {
        const H: f32 = 1e-3;
        for &t in times {
            let k = compute_motion(config, t);
            let before = compute_motion(config, t - H);
            let after = compute_motion(config, t + H);
            for i in 0..3 {
                let num_vel = (after.pos[i] - before.pos[i]) / (2.0 * H);
                let num_accel = (after.vel[i] - before.vel[i]) / (2.0 * H);
                assert!(
                    (k.vel[i] - num_vel).abs() < 0.05,
                    "vel[{i}] at t={t}: analytic {} vs numeric {num_vel}",
                    k.vel[i]
                );
                assert!(
                    (k.accel[i] - num_accel).abs() < 0.5,
                    "accel[{i}] at t={t}: analytic {} vs numeric {num_accel}",
                    k.accel[i]
                );
            }
        }
    }

    #[test]
    fn manual_holds_base() {
        let k = compute_motion(&tracker(MotionPattern::Manual), 12.34);
        assert_eq!(k.pos, [1.0, 2.0, 3.0]);
        assert_eq!(k.vel, [0.0; 3]);
        assert_eq!(k.accel, [0.0; 3]);
    }

    #[test]
    fn sine_and_circle_derivatives() {
        let sine = tracker(MotionPattern::Sine {
            axis: Axis::Y,
            amplitude_m: 2.0,
            period_s: 4.0,
        });
        assert_analytic_derivatives(&sine, &[0.0, 1.0, 2.7]);
        // Quarter period: peak of the bounce.
        assert!((compute_motion(&sine, 1.0).pos[1] - 4.0).abs() < 1e-3);

        let circle = tracker(MotionPattern::Circle {
            radius_m: 3.0,
            period_s: 8.0,
        });
        assert_analytic_derivatives(&circle, &[0.5, 3.0, 6.1]);
        assert_eq!(compute_motion(&circle, 0.0).pos, [4.0, 2.0, 3.0]);
        // Zero periods are safe.
        let degenerate = tracker(MotionPattern::Sine {
            axis: Axis::Z,
            amplitude_m: 1.0,
            period_s: 0.0,
        });
        assert_eq!(compute_motion(&degenerate, 5.0).pos, [1.0, 2.0, 3.0]);
    }

    #[test]
    fn lissajous_derivatives_and_bounds() {
        let config = tracker(MotionPattern::Lissajous {
            freq_hz: [0.25, 0.5, 0.125],
            amplitude_m: [2.0, 1.0, 3.0],
            phase_deg: [0.0, 90.0, 45.0],
        });
        assert_analytic_derivatives(&config, &[0.1, 0.7, 1.9, 3.3]);
        for t in 0..100 {
            let k = compute_motion(&config, t as f32 * 0.13);
            assert!((k.pos[0] - 1.0).abs() <= 2.0 + 1e-4);
            assert!((k.pos[1] - 2.0).abs() <= 1.0 + 1e-4);
            assert!((k.pos[2] - 3.0).abs() <= 3.0 + 1e-4);
        }
    }

    #[test]
    fn wander_stays_in_box_and_is_deterministic() {
        let config = tracker(MotionPattern::Wander {
            speed: 0.2,
            extent_m: [4.0, 2.0, 4.0],
        });
        assert_analytic_derivatives(&config, &[0.5, 2.5, 7.0]);
        for t in 0..200 {
            let k = compute_motion(&config, t as f32 * 0.31);
            assert!((k.pos[0] - 1.0).abs() <= 2.0 + 1e-3);
            assert!((k.pos[1] - 2.0).abs() <= 1.0 + 1e-3);
            assert!((k.pos[2] - 3.0).abs() <= 2.0 + 1e-3);
        }
        // Deterministic: same config + t → same output.
        assert_eq!(compute_motion(&config, 5.0), compute_motion(&config, 5.0));
        // Different tracker id → different path.
        let other = TrackerConfig { id: 8, ..config.clone() };
        assert_ne!(compute_motion(&config, 5.0).pos, compute_motion(&other, 5.0).pos);
    }

    #[test]
    fn waypoint_visits_endpoints_and_sets_target() {
        let points = vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0]];
        // Ping-pong at 1 m/s over a 10 m segment: t=0 at A, t=10 at B, t=20 back at A.
        let config = tracker(MotionPattern::Waypoint {
            points: points.clone(),
            speed_mps: 1.0,
            ping_pong: true,
        });
        let at = |t: f32| compute_motion(&config, t);
        assert!((at(0.0).pos[0] - 0.0).abs() < 1e-3);
        assert!((at(10.0).pos[0] - 10.0).abs() < 1e-3);
        assert!((at(20.0).pos[0] - 0.0).abs() < 1e-3);
        // Midway: eased but between endpoints, heading for B.
        let mid = at(5.0);
        assert!(mid.pos[0] > 0.0 && mid.pos[0] < 10.0);
        assert_eq!(mid.target, Some([10.0, 0.0, 0.0]));
        // Loop mode returns to start via the closing segment.
        let loop_config = tracker(MotionPattern::Waypoint {
            points: vec![[0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [10.0, 0.0, 10.0]],
            speed_mps: 1.0,
            ping_pong: false,
        });
        // Total loop ≈ 10 + 10 + √200 ≈ 34.14; at t=0 and t=total we're at A.
        let total = 20.0 + 200f32.sqrt();
        assert!((compute_motion(&loop_config, total).pos[0]).abs() < 0.05);
        // Degenerate configs are safe.
        assert_eq!(
            compute_motion(&tracker(MotionPattern::Waypoint { points: vec![], speed_mps: 1.0, ping_pong: false }), 3.0).pos,
            [1.0, 2.0, 3.0]
        );
    }

    #[test]
    fn pendulum_swings_below_pivot() {
        let config = tracker(MotionPattern::Pendulum {
            length_m: 2.0,
            max_angle_deg: 30.0,
            period_s: 4.0,
            azimuth_deg: 0.0,
        });
        assert_analytic_derivatives(&config, &[0.3, 1.1, 2.6]);
        // t=0: θ=0 → straight down.
        let rest = compute_motion(&config, 0.0);
        assert!((rest.pos[0] - 1.0).abs() < 1e-4);
        assert!((rest.pos[1] - 0.0).abs() < 1e-4); // 2.0 base - 2.0 length
        // Quarter period: θ = θmax → maximum x displacement, higher y.
        let peak = compute_motion(&config, 1.0);
        assert!((peak.pos[0] - (1.0 + 2.0 * 30f32.to_radians().sin())).abs() < 1e-3);
        assert!(peak.pos[1] > rest.pos[1]);
        // Azimuth 90° swings along z instead.
        let config_z = tracker(MotionPattern::Pendulum {
            length_m: 2.0,
            max_angle_deg: 30.0,
            period_s: 4.0,
            azimuth_deg: 90.0,
        });
        let peak_z = compute_motion(&config_z, 1.0);
        assert!((peak_z.pos[0] - 1.0).abs() < 1e-3);
        assert!(peak_z.pos[2] > 3.0);
    }

    fn linear(axis: Axis, start_m: [f32; 3], end_m: [f32; 3], speed_mps: f32) -> TrackerConfig {
        tracker(MotionPattern::Linear {
            axis,
            start_m,
            end_m,
            speed_mps,
        })
    }

    #[test]
    fn linear_reports_scalar_distance_on_one_axis() {
        // 10 m of travel at 1 m/s → 10 s per leg, 20 s per cycle.
        let config = linear(Axis::X, [0.0, 0.0, 0.0], [0.0, 10.0, 0.0], 1.0);
        assert_analytic_derivatives(&config, &[0.7, 3.0, 9.4, 12.5, 18.2]);

        for &t in &[0.0, 20.0, 40.0] {
            assert!(compute_motion(&config, t).pos[0].abs() < 1e-3, "t={t}");
        }
        // Half a cycle in, it is parked at the far end.
        assert!((compute_motion(&config, 10.0).pos[0] - 10.0).abs() < 1e-3);

        // Off-axis components are hard zero, the on-axis value stays in 0..=L,
        // and the base position (1,2,3) never leaks through.
        for step in 0..200 {
            let k = compute_motion(&config, step as f32 * 0.1);
            assert_eq!([k.pos[1], k.pos[2]], [0.0, 0.0]);
            assert_eq!([k.vel[1], k.vel[2]], [0.0, 0.0]);
            assert_eq!([k.accel[1], k.accel[2]], [0.0, 0.0]);
            assert!((-1e-3..=10.0 + 1e-3).contains(&k.pos[0]));
        }

        // Same travel, reported on Z instead.
        let on_z = linear(Axis::Z, [0.0, 0.0, 0.0], [0.0, 10.0, 0.0], 1.0);
        let k = compute_motion(&on_z, 10.0);
        assert_eq!([k.pos[0], k.pos[1]], [0.0, 0.0]);
        assert!((k.pos[2] - 10.0).abs() < 1e-3);
    }

    #[test]
    fn linear_length_is_the_diagonal() {
        // (0,0,0) → (10,10,0) is √200 ≈ 14.142 m of track, not 10.
        let config = linear(Axis::X, [0.0, 0.0, 0.0], [10.0, 10.0, 0.0], 2.0);
        let len = 200f32.sqrt();
        let leg = len / 2.0;
        assert!((compute_motion(&config, leg).pos[0] - len).abs() < 1e-3);
        assert!(compute_motion(&config, 2.0 * leg).pos[0].abs() < 1e-3);
        // Peak speed is 1.5× the average, average being what speed_mps means.
        let peak = compute_motion(&config, leg / 2.0).vel[0];
        assert!((peak - 3.0).abs() < 1e-3, "peak speed {peak}");
    }

    #[test]
    fn linear_velocity_reverses_and_target_flips() {
        let config = linear(Axis::Y, [0.0, 0.0, 0.0], [6.0, 0.0, 0.0], 1.0);
        // Leg time 6 s: outbound heads for 6.0, return heads for 0.0.
        let out = compute_motion(&config, 3.0);
        assert!(out.vel[1] > 0.0);
        assert_eq!(out.target, Some([0.0, 6.0, 0.0]));
        let back = compute_motion(&config, 9.0);
        assert!(back.vel[1] < 0.0);
        assert_eq!(back.target, Some([0.0; 3]));
        // Eased to a stop at both ends.
        assert!(compute_motion(&config, 0.0).vel[1].abs() < 1e-4);
        assert!(compute_motion(&config, 6.0).vel[1].abs() < 1e-4);
    }

    #[test]
    fn linear_degenerate_configs_rest_at_zero() {
        let zero_length = linear(Axis::X, [4.0, 5.0, 6.0], [4.0, 5.0, 6.0], 1.0);
        let stopped = linear(Axis::X, [0.0, 0.0, 0.0], [0.0, 10.0, 0.0], 0.0);
        for config in [zero_length, stopped] {
            let k = compute_motion(&config, 7.5);
            assert_eq!(k.pos, [0.0; 3]);
            assert_eq!(k.vel, [0.0; 3]);
            assert_eq!(k.accel, [0.0; 3]);
            assert_eq!(k.target, None);
        }
    }

    /// Sweep `compute_motion` on a fixed sample grid, the way the engine and
    /// the UI poll do, and return the observed (min, max) on one axis.
    fn sweep(config: &TrackerConfig, axis: usize, rate_hz: u32, seconds: f32) -> (f32, f32) {
        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for n in 0..(rate_hz as f32 * seconds) as u32 {
            let pos = compute_motion(config, n as f32 / rate_hz as f32).pos[axis];
            min = min.min(pos);
            max = max.max(pos);
        }
        (min, max)
    }

    /// Sampled at the engine's 60 Hz grid and at the 30 Hz readout rate, the
    /// generator reaches both ends of the track, including a track whose
    /// turnarounds never land on a sample instant. Anything that hides the
    /// ends from a stream is therefore downstream of this function (e.g. the
    /// dropout gate; see `phase_locked_dropout_hides_the_turnarounds`).
    #[test]
    fn linear_sampled_stream_reaches_both_endpoints() {
        // The engine's own grid: 60 Hz, three full out-and-back cycles.
        let config = linear(Axis::X, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0], 1.0);
        let (min, max) = sweep(&config, 0, 60, 60.0);
        assert!(min <= 1e-3, "never reached the start: min {min}");
        assert!(max >= 10.0 - 1e-3, "never reached the end: max {max}");

        // A track whose turnarounds never land on a sample instant, sampled at
        // the 30 Hz live-readout rate: still within a millimetre of both ends.
        let awkward = linear(Axis::X, [0.0, 0.0, 0.0], [7.37, 0.0, 0.0], 1.13);
        let (min, max) = sweep(&awkward, 0, 30, 120.0);
        assert!(min <= 1e-3, "never reached the start: min {min}");
        assert!(max >= 7.37 - 1e-3, "never reached the end: max {max}");
    }

    /// A dropout whose interval equals the leg time blacks out the same slice
    /// of every leg, forever.
    ///
    /// With a 10 s leg (10 m at 1 m/s) and a dropout every 10 s for 2 s,
    /// `is_transmitting` passes `[0,8)` of each window, so each leg is cut at
    /// p = 0.8 and p = 0.2. The last value a receiver sees before each blackout
    /// is 10*smoothstep(0.8) = 8.96 outbound and 10*smoothstep(0.2) = 1.04 on
    /// the return; holding it through the gap reads as a turnaround short of
    /// the real end. The displayed-stream consequence is tested in
    /// `server_engine`; this pins the gate arithmetic.
    #[test]
    fn phase_locked_dropout_hides_the_turnarounds() {
        let mut config = linear(Axis::X, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0], 1.0);
        config.dropout = Some(Dropout { interval_s: 10.0, duration_s: 2.0 });

        // Outbound leg: transmitted up to p = 0.8, then dark through the top.
        // 8.96 is the value *at* the boundary — 10·smoothstep(0.8) — which is
        // the ceiling the stream approaches; the last 60 Hz sample lands just
        // under it.
        let at_boundary = compute_motion(&config, 8.0).pos[0];
        assert!((at_boundary - 8.96).abs() < 1e-3, "boundary value: {at_boundary}");
        let last_up = compute_motion(&config, 8.0 - 1.0 / 60.0).pos[0];
        assert!(
            (8.90..=8.96).contains(&last_up),
            "last transmitted value climbing: {last_up}"
        );
        for n in 0..120 {
            let t = 8.0 + n as f32 / 60.0; // [8,10): the whole approach to 10 m
            assert!(!is_transmitting(config.dropout, t), "t={t} should be dark");
        }

        // Return leg: dark again through the approach to 0. Same story at the
        // bottom — 10·smoothstep(0.2) = 1.04 is the floor, approached from above.
        let at_boundary = compute_motion(&config, 18.0).pos[0];
        assert!((at_boundary - 1.04).abs() < 1e-3, "boundary value: {at_boundary}");
        let last_down = compute_motion(&config, 18.0 - 1.0 / 60.0).pos[0];
        assert!(
            (1.04..=1.10).contains(&last_down),
            "last transmitted value descending: {last_down}"
        );
        for n in 0..120 {
            let t = 18.0 + n as f32 / 60.0;
            assert!(!is_transmitting(config.dropout, t), "t={t} should be dark");
        }

        // The blackout lands on the same phase every cycle — never drifts.
        for cycle in 0..5 {
            let t = cycle as f32 * 20.0 + 9.0;
            assert!(!is_transmitting(config.dropout, t), "cycle {cycle} drifted");
        }
    }

    /// An interval that isn't commensurate with the cycle walks the blackout
    /// around the motion, so the endpoints survive on most passes.
    #[test]
    fn unlocked_dropout_still_shows_the_endpoints() {
        let mut config = linear(Axis::X, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0], 1.0);
        config.dropout = Some(Dropout { interval_s: 7.0, duration_s: 1.5 });

        let mut min = f32::INFINITY;
        let mut max = f32::NEG_INFINITY;
        for n in 0..(60 * 140) {
            let t = n as f32 / 60.0;
            if !is_transmitting(config.dropout, t) {
                continue;
            }
            let pos = compute_motion(&config, t).pos[0];
            min = min.min(pos);
            max = max.max(pos);
        }
        assert!(min <= 1e-3, "start never transmitted: {min}");
        assert!(max >= 10.0 - 1e-3, "end never transmitted: {max}");
    }

    /// The drawn guide is the geometry the tracker actually reports: every
    /// sampled position lies on it and both ends are attained, so the plot
    /// can't hold its own opinion about where the track is.
    #[test]
    fn reported_track_matches_the_generator() {
        let config = linear(Axis::X, [0.0, 0.0, 0.0], [10.0, 0.0, 0.0], 1.0);
        let (kind, track) = reported_track(&config).expect("linear has a track");
        assert_eq!(kind, TrackGuideKind::Linear);
        assert_eq!(track, vec![[0.0; 3], [10.0, 0.0, 0.0]]);

        // Every sampled position lies on the guide, and both ends are attained.
        let (min, max) = sweep(&config, 0, 60, 40.0);
        assert!((min - track[0][0]).abs() < 1e-3, "min {min}");
        assert!((max - track[1][0]).abs() < 1e-3, "max {max}");

        // Reported space, not config space: endpoints off-axis still put the
        // guide on `axis`, matching where compute_motion writes the scalar.
        let diagonal = linear(Axis::Z, [0.0, 0.0, 0.0], [10.0, 10.0, 0.0], 1.0);
        let (_, track) = reported_track(&diagonal).expect("linear has a track");
        let len = 200f32.sqrt();
        assert!((track[1][2] - len).abs() < 1e-3, "guide end {:?}", track[1]);
        assert_eq!([track[1][0], track[1][1]], [0.0, 0.0]);

        // Degenerate configs draw nothing rather than a zero-length stub.
        assert!(reported_track(&linear(Axis::X, [0.0; 3], [0.0; 3], 1.0)).is_none());
        assert!(reported_track(&tracker(MotionPattern::Manual)).is_none());
    }

    #[test]
    fn linear_non_finite_configs_rest_with_finite_kinematics() {
        let inf = f32::INFINITY;
        let configs = [
            linear(Axis::X, [0.0; 3], [inf, 0.0, 0.0], 1.0),
            linear(Axis::X, [0.0; 3], [f32::NAN, 0.0, 0.0], 1.0),
            linear(Axis::X, [-inf, 0.0, 0.0], [inf, 0.0, 0.0], 1.0),
            linear(Axis::X, [0.0; 3], [1e30, 0.0, 0.0], 1.0),
            linear(Axis::X, [0.0; 3], [10.0, 0.0, 0.0], inf),
            linear(Axis::X, [0.0; 3], [10.0, 0.0, 0.0], f32::NAN),
        ];
        for config in configs {
            for &t in &[0.0, 3.3, 1000.0] {
                let k = compute_motion(&config, t);
                assert_eq!(k.pos, [0.0; 3], "{:?}", config.motion);
                assert_eq!(k.vel, [0.0; 3]);
                assert_eq!(k.accel, [0.0; 3]);
                assert_eq!(k.target, None);
            }
            assert!(reported_track(&config).is_none(), "{:?}", config.motion);
        }
    }

    #[test]
    fn reported_track_waypoint_polyline() {
        let points = vec![[0.0, 0.0, 0.0], [4.0, 0.0, 0.0], [4.0, 0.0, 3.0]];
        let waypoint = |points: Vec<[f32; 3]>, ping_pong: bool| {
            tracker(MotionPattern::Waypoint { points, speed_mps: 1.0, ping_pong })
        };

        // Looping: the closing segment back to the first point is drawn.
        let (kind, track) = reported_track(&waypoint(points.clone(), false)).expect("track");
        assert_eq!(kind, TrackGuideKind::Waypoint);
        let mut closed = points.clone();
        closed.push(points[0]);
        assert_eq!(track, closed);

        // Ping-pong reflects instead of closing: exactly the points.
        let (kind, track) = reported_track(&waypoint(points.clone(), true)).expect("track");
        assert_eq!(kind, TrackGuideKind::Waypoint);
        assert_eq!(track, points);

        // Fewer than two points is not a path.
        assert!(reported_track(&waypoint(vec![[1.0; 3]], true)).is_none());
        assert!(reported_track(&waypoint(vec![], false)).is_none());
    }

    #[test]
    fn ori_modes() {
        let mut config = tracker(MotionPattern::Manual);
        assert_eq!(compute_ori(&config, 1.0, [0.0; 3]), None);

        config.ori = OriMode::Fixed { axis: [0.0, 2.0, 0.0], angle_deg: 90.0 };
        let ori = compute_ori(&config, 0.0, [0.0; 3]).unwrap();
        assert!((ori[1] - std::f32::consts::FRAC_PI_2).abs() < 1e-5);

        config.ori = OriMode::Spin { axis: Axis::Y, period_s: 4.0 };
        let quarter = compute_ori(&config, 1.0, [0.0; 3]).unwrap();
        assert!((quarter[1] - std::f32::consts::FRAC_PI_2).abs() < 1e-4);
        // Absolute, wrapped: t = period → back to 0.
        let full = compute_ori(&config, 4.0, [0.0; 3]).unwrap();
        assert!(full[1].abs() < 1e-3);

        config.ori = OriMode::FacePath;
        assert_eq!(compute_ori(&config, 0.0, [0.0, 0.0, 0.0]), None);
        let facing_x = compute_ori(&config, 0.0, [1.0, 0.0, 0.0]).unwrap();
        assert!((facing_x[1] - std::f32::consts::FRAC_PI_2).abs() < 1e-5);
    }

    #[test]
    fn dropout_windows() {
        let d = Some(Dropout { interval_s: 10.0, duration_s: 2.0 });
        assert!(is_transmitting(None, 123.0));
        assert!(is_transmitting(d, 0.0));
        assert!(is_transmitting(d, 7.9));
        assert!(!is_transmitting(d, 8.1)); // last 2 s of the 10 s cycle
        assert!(!is_transmitting(d, 9.9));
        assert!(is_transmitting(d, 10.1)); // next cycle
        // Degenerate configs never drop.
        assert!(is_transmitting(Some(Dropout { interval_s: 0.0, duration_s: 1.0 }), 5.0));
    }
}

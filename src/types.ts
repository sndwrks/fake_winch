// TypeScript mirrors of src-tauri/src/models.rs — keep the two in sync.

export type Axis = "x" | "y" | "z";

export type Vec3 = [number, number, number];

export type MotionPattern =
  | { type: "manual" }
  | { type: "sine"; axis: Axis; amplitudeM: number; periodS: number }
  | { type: "circle"; radiusM: number; periodS: number }
  | { type: "lissajous"; freqHz: Vec3; amplitudeM: Vec3; phaseDeg: Vec3 }
  | { type: "wander"; speed: number; extentM: Vec3 }
  | { type: "waypoint"; points: Vec3[]; speedMps: number; pingPong: boolean }
  | {
      type: "pendulum";
      lengthM: number;
      maxAngleDeg: number;
      periodS: number;
      azimuthDeg: number;
    }
  // Reports distance travelled along the track as a scalar on `axis` — the
  // other two axes are 0 and `position` is ignored. See models.rs.
  | { type: "linear"; axis: Axis; startM: Vec3; endM: Vec3; speedMps: number };

export type OriMode =
  | { type: "none" }
  | { type: "fixed"; axis: Vec3; angleDeg: number }
  | { type: "spin"; axis: Axis; periodS: number }
  | { type: "facePath" };

export interface Dropout {
  intervalS: number;
  durationS: number;
}

export interface TrackerConfig {
  id: number;
  name: string;
  position: Vec3;
  motion: MotionPattern;
  ori: OriMode;
  validity: number;
  dropout: Dropout | null;
}

export interface ServerConfig {
  systemName: string;
  trackers: TrackerConfig[];
}

export interface AppSettings {
  server: ServerConfig;
  dataRateHz: number;
  interfaceIp: string | null;
}

export interface NetworkInterface {
  name: string;
  ip: string;
}

export interface ServerStatus {
  running: boolean;
  error: string | null;
}

export interface ClientStatus {
  running: boolean;
  error: string | null;
}

export interface LiveTracker {
  id: number;
  position: Vec3;
  /** False during a dropout blackout — the position is still advancing, but
      nothing is on the wire. See models.rs. */
  transmitting: boolean;
}

/** A tracker's reported path, drawn in the plot as a reference track. */
export interface TrackGuide {
  id: number;
  name: string;
  kind: "linear" | "waypoint";
  /** Polyline in reported space — for linear that is origin → len·axis, not
      startM → endM. See motion.rs reported_track. */
  points: Vec3[];
}

export interface TrackerData {
  id: number;
  name: string | null;
  position: Vec3;
  speed: Vec3 | null;
  ori: Vec3 | null;
  accel: Vec3 | null;
  trgtpos: Vec3 | null;
  status: number | null;
  timestampUs: number;
  lastSeenMs: number;
}

export interface SourceSnapshot {
  addr: string;
  systemName: string | null;
  packetsPerSec: number;
  trackers: TrackerData[];
}

export interface ClientSnapshot {
  sources: SourceSnapshot[];
}

export interface ChunkNode {
  id: number;
  name: string;
  dataLen: number;
  hasSubchunks: boolean;
  summary: string | null;
  children: ChunkNode[];
}

export interface PacketRecord {
  /** Stable capture id — survives refreshes, unlike a list index. */
  seq: number;
  srcAddr: string;
  ageMs: number;
  size: number;
  root: string;
  hex: string[];
  tree: ChunkNode | null;
}

export const PSN_ADDRESS = "236.10.10.10:56565";

/** A tracker is considered lost after this long without a DATA packet. */
export const STALE_AFTER_MS = 2000;

import type { Axis, MotionPattern, OriMode, TrackerConfig, Vec3 } from "../types.ts";
import { useLiveTracker } from "../lib/liveStore.ts";
import { Button } from "../ui/components/Button.tsx";
import { Close } from "../ui/components/glyphs.tsx";
import { cx } from "../ui/components/cx.ts";
import { Input } from "../ui/components/Input.tsx";
import { Label } from "../ui/components/Label.tsx";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "../ui/components/Select.tsx";
import { Slider } from "../ui/components/Slider.tsx";
import { Switch } from "../ui/components/Switch.tsx";
import styles from "./TrackerEditor.module.css";

const AXES: Axis[] = ["x", "y", "z"];
const POSITION_RANGE_M = 10;

/**
 * Default dropout. An interval equal to (or evenly dividing) a linear track's
 * leg time blacks out the same slice of every leg; the default linear track is
 * 10 m at 1 m/s = 10 s legs, so the default interval is chosen not to line up
 * with it. Only a default: other track lengths can still line up.
 */
const DEFAULT_DROPOUT = { intervalS: 7, durationS: 1.5 };

/** Mirrors the backend's length computation in src-tauri/src/motion.rs; keep in step. */
function linearLengthM(startM: Vec3, endM: Vec3): number {
  const [dx, dy, dz] = [0, 1, 2].map((i) => endM[i] - startM[i]);
  return Math.sqrt(dx * dx + dy * dy + dz * dz);
}

interface TrackerEditorProps {
  tracker: TrackerConfig;
  onChange: (tracker: TrackerConfig) => void;
  onPositionChange: (id: number, position: Vec3) => void;
  onRemove: (id: number) => void;
}

/**
 * Live position readout, isolated so the 30 Hz updates re-render only this
 * <code> element. Never lift the live position into props/state that reach
 * the sliders: re-rendering Radix sliders at 30 Hz leaks WebContent memory
 * (~13 KB per slider re-render, WebKit macOS).
 */
function LiveReadout({ id }: { id: number }) {
  const live = useLiveTracker(id);
  if (!live) return null;
  // Position keeps advancing during a dropout blackout while nothing is
  // transmitted, so the readout is muted and tagged "dropout" to show it is
  // not what receivers see.
  return (
    <>
      <code className={cx(styles.live, !live.transmitting && styles.liveMuted)}>
        {live.position.map(formatMeters).join("  ")}
      </code>
      {live.transmitting ? null : <span className={styles.dropoutChip}>dropout</span>}
    </>
  );
}

function defaultMotion(type: string): MotionPattern {
  switch (type) {
    case "sine":
      return { type: "sine", axis: "y", amplitudeM: 2, periodS: 4 };
    case "circle":
      return { type: "circle", radiusM: 3, periodS: 8 };
    case "lissajous":
      return {
        type: "lissajous",
        freqHz: [0.25, 0.5, 0],
        amplitudeM: [3, 1.5, 0],
        phaseDeg: [0, 90, 0],
      };
    case "wander":
      return { type: "wander", speed: 0.15, extentM: [4, 2, 4] };
    case "waypoint":
      return {
        type: "waypoint",
        points: [
          [-3, 1, -3],
          [3, 1, -3],
          [3, 1, 3],
        ],
        speedMps: 1,
        pingPong: false,
      };
    case "pendulum":
      return { type: "pendulum", lengthM: 3, maxAngleDeg: 25, periodS: 4, azimuthDeg: 0 };
    case "linear":
      return { type: "linear", axis: "x", startM: [0, 0, 0], endM: [10, 0, 0], speedMps: 1 };
    default:
      return { type: "manual" };
  }
}

function defaultOri(type: string): OriMode {
  switch (type) {
    case "fixed":
      return { type: "fixed", axis: [0, 1, 0], angleDeg: 0 };
    case "spin":
      return { type: "spin", axis: "y", periodS: 4 };
    case "facePath":
      return { type: "facePath" };
    default:
      return { type: "none" };
  }
}

function formatMeters(value: number): string {
  return value.toFixed(2);
}

function NumberField({
  label,
  value,
  onChange,
  step = 0.1,
  min,
}: {
  label: string;
  value: number;
  onChange: (v: number) => void;
  step?: number;
  min?: number;
}) {
  return (
    <>
      <Label>{label}</Label>
      <Input
        type="number"
        step={step}
        min={min}
        className={styles.number}
        value={value}
        aria-label={label}
        onChange={(e) => {
          const v = e.target.valueAsNumber;
          if (!Number.isNaN(v)) onChange(v);
        }}
      />
    </>
  );
}

function Vec3Field({
  label,
  value,
  onChange,
  step = 0.1,
}: {
  label: string;
  value: Vec3;
  onChange: (v: Vec3) => void;
  step?: number;
}) {
  return (
    <>
      <Label>{label}</Label>
      {AXES.map((axis, i) => (
        <Input
          key={axis}
          type="number"
          step={step}
          className={styles.numberNarrow}
          value={value[i]}
          aria-label={`${label} ${axis}`}
          onChange={(e) => {
            const v = e.target.valueAsNumber;
            if (Number.isNaN(v)) return;
            const next = [...value] as Vec3;
            next[i] = v;
            onChange(next);
          }}
        />
      ))}
    </>
  );
}

function MotionParams({
  motion,
  onChange,
}: {
  motion: MotionPattern;
  onChange: (m: MotionPattern) => void;
}) {
  switch (motion.type) {
    case "manual":
      return null;
    case "sine":
      return (
        <div className={styles.params}>
          <Label>axis</Label>
          <Select
            value={motion.axis}
            onValueChange={(axis) => onChange({ ...motion, axis: axis as Axis })}
          >
            <SelectTrigger aria-label="Sine axis" className={styles.axisSelect}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {AXES.map((axis) => (
                <SelectItem key={axis} value={axis}>
                  {axis}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <NumberField label="amp m" value={motion.amplitudeM} onChange={(v) => onChange({ ...motion, amplitudeM: v })} />
          <NumberField label="period s" value={motion.periodS} min={0.1} onChange={(v) => onChange({ ...motion, periodS: v })} />
        </div>
      );
    case "circle":
      return (
        <div className={styles.params}>
          <NumberField label="radius m" value={motion.radiusM} onChange={(v) => onChange({ ...motion, radiusM: v })} />
          <NumberField label="period s" value={motion.periodS} min={0.1} onChange={(v) => onChange({ ...motion, periodS: v })} />
        </div>
      );
    case "lissajous":
      return (
        <div className={styles.paramsStack}>
          <div className={styles.params}>
            <Vec3Field label="freq Hz" step={0.05} value={motion.freqHz} onChange={(v) => onChange({ ...motion, freqHz: v })} />
          </div>
          <div className={styles.params}>
            <Vec3Field label="amp m" value={motion.amplitudeM} onChange={(v) => onChange({ ...motion, amplitudeM: v })} />
          </div>
          <div className={styles.params}>
            <Vec3Field label="phase °" step={15} value={motion.phaseDeg} onChange={(v) => onChange({ ...motion, phaseDeg: v })} />
          </div>
        </div>
      );
    case "wander":
      return (
        <div className={styles.params}>
          <NumberField label="tempo" step={0.05} min={0.01} value={motion.speed} onChange={(v) => onChange({ ...motion, speed: v })} />
          <Vec3Field label="extent m" value={motion.extentM} onChange={(v) => onChange({ ...motion, extentM: v })} />
        </div>
      );
    case "waypoint":
      return (
        <div className={styles.paramsStack}>
          <div className={styles.params}>
            <NumberField label="speed m/s" min={0.1} value={motion.speedMps} onChange={(v) => onChange({ ...motion, speedMps: v })} />
            <Label>ping-pong</Label>
            <Switch
              checked={motion.pingPong}
              aria-label="Ping-pong"
              onCheckedChange={(pingPong) => onChange({ ...motion, pingPong })}
            />
            <Button
              size="sm"
              onClick={() =>
                onChange({ ...motion, points: [...motion.points, [0, 1, 0]] })
              }
            >
              + point
            </Button>
          </div>
          {motion.points.map((point, index) => (
            <div key={index} className={styles.params}>
              <Vec3Field
                label={`p${index + 1}`}
                value={point}
                onChange={(v) => {
                  const points = motion.points.map((p, i) => (i === index ? v : p));
                  onChange({ ...motion, points });
                }}
              />
              <Button
                variant="ghost"
                size="sm"
                aria-label={`Remove point ${index + 1}`}
                disabled={motion.points.length <= 2}
                onClick={() =>
                  onChange({ ...motion, points: motion.points.filter((_, i) => i !== index) })
                }
              >
                <Close />
              </Button>
            </div>
          ))}
        </div>
      );
    case "pendulum":
      return (
        <div className={styles.params}>
          <NumberField label="length m" min={0.1} value={motion.lengthM} onChange={(v) => onChange({ ...motion, lengthM: v })} />
          <NumberField label="angle °" step={5} value={motion.maxAngleDeg} onChange={(v) => onChange({ ...motion, maxAngleDeg: v })} />
          <NumberField label="period s" min={0.1} value={motion.periodS} onChange={(v) => onChange({ ...motion, periodS: v })} />
          <NumberField label="azimuth °" step={15} value={motion.azimuthDeg} onChange={(v) => onChange({ ...motion, azimuthDeg: v })} />
        </div>
      );
    case "linear": {
      // The endpoints only set the travel length — the tracker reports that
      // distance as a scalar — so show the length the two of them work out to.
      const lengthM = linearLengthM(motion.startM, motion.endM);
      return (
        <div className={styles.paramsStack}>
          <div className={styles.params}>
            <Vec3Field label="start m" value={motion.startM} onChange={(v) => onChange({ ...motion, startM: v })} />
          </div>
          <div className={styles.params}>
            <Vec3Field label="end m" value={motion.endM} onChange={(v) => onChange({ ...motion, endM: v })} />
          </div>
          <div className={styles.params}>
            <Label>axis</Label>
            <Select
              value={motion.axis}
              onValueChange={(axis) => onChange({ ...motion, axis: axis as Axis })}
            >
              <SelectTrigger aria-label="Linear axis" className={styles.axisSelect}>
                <SelectValue />
              </SelectTrigger>
              <SelectContent>
                {AXES.map((axis) => (
                  <SelectItem key={axis} value={axis}>
                    {axis}
                  </SelectItem>
                ))}
              </SelectContent>
            </Select>
            <NumberField label="speed m/s" min={0} value={motion.speedMps} onChange={(v) => onChange({ ...motion, speedMps: v })} />
            <span className={styles.derived}>
              length {formatMeters(lengthM)} m · base position unused
            </span>
          </div>
        </div>
      );
    }
  }
}

function OriParams({ ori, onChange }: { ori: OriMode; onChange: (o: OriMode) => void }) {
  switch (ori.type) {
    case "fixed":
      return (
        <>
          <Vec3Field label="axis" value={ori.axis} onChange={(v) => onChange({ ...ori, axis: v })} />
          <NumberField label="angle °" step={15} value={ori.angleDeg} onChange={(v) => onChange({ ...ori, angleDeg: v })} />
        </>
      );
    case "spin":
      return (
        <>
          <Label>axis</Label>
          <Select value={ori.axis} onValueChange={(axis) => onChange({ ...ori, axis: axis as Axis })}>
            <SelectTrigger aria-label="Spin axis" className={styles.axisSelect}>
              <SelectValue />
            </SelectTrigger>
            <SelectContent>
              {AXES.map((axis) => (
                <SelectItem key={axis} value={axis}>
                  {axis}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <NumberField label="period s" min={0.1} value={ori.periodS} onChange={(v) => onChange({ ...ori, periodS: v })} />
        </>
      );
    default:
      return null;
  }
}

export function TrackerEditor({
  tracker,
  onChange,
  onPositionChange,
  onRemove,
}: TrackerEditorProps) {
  const setAxisValue = (axisIndex: number, value: number) => {
    if (Number.isNaN(value)) return;
    const position = [...tracker.position] as Vec3;
    position[axisIndex] = value;
    onPositionChange(tracker.id, position);
  };

  const { motion, ori, dropout } = tracker;
  const baseLabel = motion.type === "pendulum" ? "pivot" : "base";

  return (
    <div className={styles.editor}>
      <div className={styles.row}>
        <code className={styles.id}>#{tracker.id}</code>
        <Input
          className={styles.name}
          value={tracker.name}
          aria-label="Tracker name"
          onChange={(e) => onChange({ ...tracker, name: e.target.value })}
        />
        <Select
          value={motion.type}
          onValueChange={(type) => onChange({ ...tracker, motion: defaultMotion(type) })}
        >
          <SelectTrigger aria-label="Motion pattern" className={styles.motionSelect}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="manual">manual</SelectItem>
            <SelectItem value="sine">sine</SelectItem>
            <SelectItem value="circle">circle</SelectItem>
            <SelectItem value="lissajous">lissajous</SelectItem>
            <SelectItem value="wander">wander</SelectItem>
            <SelectItem value="waypoint">waypoint</SelectItem>
            <SelectItem value="pendulum">pendulum</SelectItem>
            <SelectItem value="linear">linear</SelectItem>
          </SelectContent>
        </Select>

        <LiveReadout id={tracker.id} />

        <Button
          variant="ghost"
          size="icon"
          className={styles.remove}
          aria-label={`Remove tracker ${tracker.name}`}
          onClick={() => onRemove(tracker.id)}
        >
          <Close />
        </Button>
      </div>

      <hr className={styles.divider} />

      <MotionParams motion={motion} onChange={(m) => onChange({ ...tracker, motion: m })} />

      <div className={styles.params}>
        <Label>ori</Label>
        <Select
          value={ori.type}
          onValueChange={(type) => onChange({ ...tracker, ori: defaultOri(type) })}
        >
          <SelectTrigger aria-label="Orientation mode" className={styles.motionSelect}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent>
            <SelectItem value="none">none</SelectItem>
            <SelectItem value="fixed">fixed</SelectItem>
            <SelectItem value="spin">spin</SelectItem>
            <SelectItem value="facePath">face path</SelectItem>
          </SelectContent>
        </Select>
        <OriParams ori={ori} onChange={(o) => onChange({ ...tracker, ori: o })} />

        <Label>validity</Label>
        <Slider
          className={styles.validity}
          aria-label={`${tracker.name} validity`}
          min={0}
          max={1}
          step={0.05}
          value={[tracker.validity]}
          onValueChange={([v]) => onChange({ ...tracker, validity: v })}
        />
        <code className={styles.validityValue}>{tracker.validity.toFixed(2)}</code>

        <Label>dropout</Label>
        <Switch
          checked={dropout !== null}
          aria-label={`${tracker.name} dropout`}
          onCheckedChange={(on) =>
            onChange({ ...tracker, dropout: on ? { ...DEFAULT_DROPOUT } : null })
          }
        />
        {dropout ? (
          <>
            <NumberField
              label="every s"
              min={0.5}
              step={0.5}
              value={dropout.intervalS}
              onChange={(v) => onChange({ ...tracker, dropout: { ...dropout, intervalS: v } })}
            />
            <NumberField
              label="for s"
              min={0.1}
              step={0.5}
              value={dropout.durationS}
              onChange={(v) => onChange({ ...tracker, dropout: { ...dropout, durationS: v } })}
            />
          </>
        ) : null}
      </div>

      {/* compute_motion ignores config.position for Linear — it reports
          travelled distance as a scalar on one axis — so the base sliders
          would be dead controls. See models.rs MotionPattern::Linear. */}
      {motion.type === "linear" ? null : (
        <>
          <hr className={styles.divider} />

          <div className={styles.axes}>
            {AXES.map((axis, axisIndex) => (
              <div key={axis} className={styles.axis}>
                <Label className={styles.axisLabel}>
                  {baseLabel} {axis}
                </Label>
                <Slider
                  aria-label={`${tracker.name} ${axis} position`}
                  min={-POSITION_RANGE_M}
                  max={POSITION_RANGE_M}
                  step={0.01}
                  value={[tracker.position[axisIndex]]}
                  onValueChange={([value]) => setAxisValue(axisIndex, value)}
                />
                <Input
                  type="number"
                  step="0.1"
                  className={styles.number}
                  value={tracker.position[axisIndex]}
                  aria-label={`${tracker.name} ${axis} position input`}
                  onChange={(e) => setAxisValue(axisIndex, e.target.valueAsNumber)}
                />
              </div>
            ))}
          </div>
        </>
      )}
    </div>
  );
}

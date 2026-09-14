import { useEffect, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import type { SourceSnapshot, TrackerData } from "../types.ts";
import { STALE_AFTER_MS } from "../types.ts";
import { Button } from "../ui/components/Button.tsx";
import { Input } from "../ui/components/Input.tsx";
import { Label } from "../ui/components/Label.tsx";
import { useTheme } from "../ui/theme.tsx";
import styles from "./PositionPlot.module.css";

const MAX_POINTS = 128;
const ISO_DIRECTION = new THREE.Vector3(1, 1, 1).normalize();
const CAMERA_DISTANCE = 100; // ortho: distance only needs to clear the frustum
const TRAIL_LENGTH = 120; // samples ≈ 2 s at 60 fps

/** How far the grid color sinks toward the background (0 = full rule color). */
const GRID_FADE = 0.1;

/** Per-source dot colors, read from these tokens in order (wraps around). */
const PALETTE_TOKENS = ["--color-accent", "--color-info", "--color-caution", "--color-good"];

interface FlatTracker {
  sourceIndex: number;
  key: string;
  tracker: TrackerData;
}

interface Trail {
  line: THREE.Line;
  geometry: THREE.BufferGeometry;
  material: THREE.LineBasicMaterial;
  positions: Float32Array;
  length: number; // valid samples
}

interface SceneHandle {
  renderer: THREE.WebGLRenderer;
  scene: THREE.Scene;
  camera: THREE.OrthographicCamera;
  controls: OrbitControls;
  points: THREE.InstancedMesh;
  arrows: THREE.InstancedMesh;
  grid: THREE.GridHelper;
  axes: THREE.AxesHelper;
  gridColor: THREE.Color;
  palette: THREE.Color[];
  paletteStale: THREE.Color[];
  rangeM: number;
}

function readToken(el: HTMLElement, name: string): string {
  return getComputedStyle(el).getPropertyValue(name).trim();
}

/** GridHelper bakes colors into vertices, so a recolor means a rebuild. */
function rebuildGrid(handle: SceneHandle) {
  handle.scene.remove(handle.grid);
  handle.grid.dispose();
  handle.grid = new THREE.GridHelper(
    handle.rangeM * 2,
    handle.rangeM * 2,
    handle.gridColor,
    handle.gridColor,
  );
  handle.scene.add(handle.grid);
}

function applyTheme(handle: SceneHandle, el: HTMLElement) {
  const background = new THREE.Color(readToken(el, "--color-surface"));
  handle.scene.background = background;
  // Sink the grid toward the background so it reads as a faint floor, not lines.
  handle.gridColor.set(readToken(el, "--color-rule")).lerp(background, GRID_FADE);
  rebuildGrid(handle);
  handle.palette = PALETTE_TOKENS.map((token) => new THREE.Color(readToken(el, token)));
  // Stale dots fade toward the background rather than using per-instance alpha.
  handle.paletteStale = handle.palette.map((c) => c.clone().lerp(background, 0.75));
}

/** Rebuild range-dependent scene pieces (grid, axes, ortho frustum). */
function applyRange(handle: SceneHandle, rangeM: number, width: number, height: number) {
  const { camera, scene } = handle;
  const aspect = height === 0 ? 1 : width / height;
  camera.top = rangeM;
  camera.bottom = -rangeM;
  camera.left = -rangeM * aspect;
  camera.right = rangeM * aspect;
  camera.updateProjectionMatrix();

  handle.rangeM = rangeM;
  rebuildGrid(handle);
  scene.remove(handle.axes);
  handle.axes.dispose();
  handle.axes = new THREE.AxesHelper(rangeM);
  scene.add(handle.axes);
}

export function PositionPlot({ sources }: { sources: SourceSnapshot[] }) {
  const containerRef = useRef<HTMLDivElement>(null);
  const labelLayerRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<SceneHandle | null>(null);
  const flatRef = useRef<FlatTracker[]>([]);
  const rangeRef = useRef(5);
  const trailsOnRef = useRef(false);
  const [rangeM, setRangeM] = useState(5);
  const [trailsOn, setTrailsOn] = useState(false);
  const { resolvedTheme } = useTheme();

  flatRef.current = sources.flatMap((source, sourceIndex) =>
    source.trackers.map((tracker) => ({
      sourceIndex,
      key: `t${sourceIndex}:${tracker.id}`,
      tracker,
    })),
  );
  rangeRef.current = rangeM;
  trailsOnRef.current = trailsOn;

  // One-time scene setup; data flows through refs, not React re-renders.
  useEffect(() => {
    const container = containerRef.current;
    const labelLayer = labelLayerRef.current;
    if (!container || !labelLayer) return;

    const renderer = new THREE.WebGLRenderer({ antialias: true });
    renderer.setPixelRatio(window.devicePixelRatio || 1);
    container.insertBefore(renderer.domElement, labelLayer);

    const scene = new THREE.Scene();
    const camera = new THREE.OrthographicCamera(-5, 5, 5, -5, 0.1, CAMERA_DISTANCE * 4);
    camera.position.copy(ISO_DIRECTION).multiplyScalar(CAMERA_DISTANCE);
    camera.lookAt(0, 0, 0);

    const controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    // The ± m input is the zoom knob; wheel-zoom composes with it via ortho zoom.
    controls.saveState();

    const pointGeometry = new THREE.SphereGeometry(0.08, 16, 12);
    const pointMaterial = new THREE.MeshBasicMaterial();
    const points = new THREE.InstancedMesh(pointGeometry, pointMaterial, MAX_POINTS);
    points.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    points.count = 0;
    scene.add(points);

    // Orientation arrows: cones pointing +Z at identity orientation.
    const arrowGeometry = new THREE.ConeGeometry(0.06, 0.3, 10);
    arrowGeometry.rotateX(Math.PI / 2);
    arrowGeometry.translate(0, 0, 0.25); // tip leads out from the dot
    const arrowMaterial = new THREE.MeshBasicMaterial();
    const arrows = new THREE.InstancedMesh(arrowGeometry, arrowMaterial, MAX_POINTS);
    arrows.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    arrows.count = 0;
    scene.add(arrows);

    const handle: SceneHandle = {
      renderer,
      scene,
      camera,
      controls,
      points,
      arrows,
      grid: new THREE.GridHelper(10, 10),
      axes: new THREE.AxesHelper(5),
      gridColor: new THREE.Color(),
      palette: [new THREE.Color()],
      paletteStale: [new THREE.Color()],
      rangeM: rangeRef.current,
    };
    scene.add(handle.grid, handle.axes);
    handleRef.current = handle;
    applyTheme(handle, container);

    const resize = () => {
      const width = container.clientWidth;
      const height = container.clientHeight;
      if (width === 0 || height === 0) return;
      renderer.setSize(width, height);
      applyRange(handle, rangeRef.current, width, height);
    };
    resize();
    const observer = new ResizeObserver(resize);
    observer.observe(container);

    const matrix = new THREE.Matrix4();
    const quaternion = new THREE.Quaternion();
    const axis = new THREE.Vector3();
    const scale = new THREE.Vector3(1, 1, 1);
    const position = new THREE.Vector3();
    const projected = new THREE.Vector3();
    const world = new THREE.Vector3();
    const labels = new Map<string, HTMLDivElement>();
    const trails = new Map<string, Trail>();

    const positionLabel = (
      key: string,
      text: string,
      labelWorld: THREE.Vector3,
      className: string,
    ) => {
      let label = labels.get(key);
      if (!label) {
        label = document.createElement("div");
        labelLayer.appendChild(label);
        labels.set(key, label);
      }
      label.textContent = text;
      label.className = className;
      projected.copy(labelWorld).project(camera);
      const x = ((projected.x + 1) / 2) * container.clientWidth;
      const y = ((1 - projected.y) / 2) * container.clientHeight;
      label.style.transform = `translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`;
    };

    const dropTrail = (key: string) => {
      const trail = trails.get(key);
      if (!trail) return;
      scene.remove(trail.line);
      trail.geometry.dispose();
      trail.material.dispose();
      trails.delete(key);
    };

    const appendTrail = (key: string, sourceIndex: number, p: [number, number, number]) => {
      let trail = trails.get(key);
      if (!trail) {
        const positions = new Float32Array(TRAIL_LENGTH * 3);
        const geometry = new THREE.BufferGeometry();
        geometry.setAttribute("position", new THREE.BufferAttribute(positions, 3));
        geometry.setDrawRange(0, 0);
        const material = new THREE.LineBasicMaterial({ transparent: true, opacity: 0.4 });
        const line = new THREE.Line(geometry, material);
        line.frustumCulled = false;
        scene.add(line);
        trail = { line, geometry, material, positions, length: 0 };
        trails.set(key, trail);
      }
      const handleNow = handleRef.current;
      if (handleNow) {
        trail.material.color = handleNow.palette[sourceIndex % handleNow.palette.length];
      }
      // Shift-append (120×3 floats — trivial); newest sample last.
      if (trail.length === TRAIL_LENGTH) {
        trail.positions.copyWithin(0, 3);
        trail.length -= 1;
      }
      const at = trail.length * 3;
      trail.positions[at] = p[0];
      trail.positions[at + 1] = p[1];
      trail.positions[at + 2] = p[2];
      trail.length += 1;
      trail.geometry.attributes.position.needsUpdate = true;
      trail.geometry.setDrawRange(0, trail.length);
    };

    let frame = 0;
    const renderLoop = () => {
      frame = requestAnimationFrame(renderLoop);
      // Tab is CSS-hidden (zero-sized container): skip all scene, label, and
      // GPU work; the loop keeps ticking so it resumes instantly on tab switch.
      if (container.clientWidth === 0 || container.clientHeight === 0) return;
      controls.update();

      const flat = flatRef.current.slice(0, MAX_POINTS);
      const seen = new Set<string>();
      points.count = flat.length;
      let arrowCount = 0;

      flat.forEach(({ sourceIndex, key, tracker }, i) => {
        const [x, y, z] = tracker.position;
        const stale = tracker.lastSeenMs > STALE_AFTER_MS;
        const paletteIndex = sourceIndex % handle.palette.length;
        const color = stale ? handle.paletteStale[paletteIndex] : handle.palette[paletteIndex];

        matrix.setPosition(x, y, z);
        points.setMatrixAt(i, matrix);
        points.setColorAt(i, color);

        if (tracker.ori) {
          const [ox, oy, oz] = tracker.ori;
          const angle = Math.hypot(ox, oy, oz);
          if (angle > 1e-6) {
            axis.set(ox / angle, oy / angle, oz / angle);
            quaternion.setFromAxisAngle(axis, angle);
          } else {
            quaternion.identity();
          }
          position.set(x, y, z);
          matrix.compose(position, quaternion, scale);
          arrows.setMatrixAt(arrowCount, matrix);
          arrows.setColorAt(arrowCount, color);
          arrowCount += 1;
        }

        seen.add(key);
        world.set(x, y, z);
        positionLabel(
          key,
          tracker.name ?? `#${tracker.id}`,
          world,
          stale ? styles.labelStale : styles.label,
        );

        if (trailsOnRef.current && !stale) {
          appendTrail(key, sourceIndex, tracker.position);
        }
      });

      points.instanceMatrix.needsUpdate = true;
      if (points.instanceColor) points.instanceColor.needsUpdate = true;
      arrows.count = arrowCount;
      arrows.instanceMatrix.needsUpdate = true;
      if (arrows.instanceColor) arrows.instanceColor.needsUpdate = true;

      // Axis tip labels
      const r = rangeRef.current;
      seen.add("ax");
      seen.add("ay");
      seen.add("az");
      positionLabel("ax", "+x", world.set(r, 0, 0), styles.axisLabel);
      positionLabel("ay", "+y", world.set(0, r, 0), styles.axisLabel);
      positionLabel("az", "+z", world.set(0, 0, r), styles.axisLabel);

      for (const [key, label] of labels) {
        if (!seen.has(key)) {
          label.remove();
          labels.delete(key);
        }
      }
      for (const key of [...trails.keys()]) {
        if (!seen.has(key) || !trailsOnRef.current) dropTrail(key);
      }

      renderer.render(scene, camera);
    };
    renderLoop();

    return () => {
      cancelAnimationFrame(frame);
      observer.disconnect();
      controls.dispose();
      pointGeometry.dispose();
      pointMaterial.dispose();
      arrowGeometry.dispose();
      arrowMaterial.dispose();
      handle.grid.dispose();
      handle.axes.dispose();
      for (const key of [...trails.keys()]) dropTrail(key);
      renderer.dispose();
      renderer.domElement.remove();
      for (const label of labels.values()) label.remove();
      handleRef.current = null;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Re-read WebGL colors from tokens when the theme flips.
  useEffect(() => {
    const handle = handleRef.current;
    const container = containerRef.current;
    if (handle && container) applyTheme(handle, container);
  }, [resolvedTheme]);

  // Range changes rebuild the frustum + grid.
  useEffect(() => {
    const handle = handleRef.current;
    const container = containerRef.current;
    if (handle && container) {
      applyRange(handle, rangeM, container.clientWidth, container.clientHeight);
    }
  }, [rangeM]);

  const resetView = () => handleRef.current?.controls.reset();

  // The default ±5 m frustum clips anything larger: a 0..10 m linear track
  // leaves the frame partway out and comes back, which reads as the motion
  // turning around early. Snap the range to enclose every plotted point.
  // User-triggered rather than continuous, so it never fights a typed range.
  const fitRange = () => {
    let extent = 0;
    for (const { tracker } of flatRef.current) {
      for (const coord of tracker.position) extent = Math.max(extent, Math.abs(coord));
    }
    setRangeM(Math.max(1, Math.ceil(extent * 1.05)));
  };

  return (
    <div className={styles.plot}>
      <div ref={containerRef} className={styles.canvasWrap} aria-label="3D tracker position plot">
        <div ref={labelLayerRef} className={styles.labelLayer} />
      </div>
      <div className={styles.controls}>
        <Label htmlFor="plot-range">± m</Label>
        <Input
          id="plot-range"
          type="number"
          min="1"
          step="1"
          className={styles.range}
          value={rangeM}
          onChange={(e) => {
            const value = e.target.valueAsNumber;
            if (!Number.isNaN(value) && value > 0) setRangeM(value);
          }}
        />
        <Button size="sm" onClick={fitRange} disabled={flatRef.current.length === 0}>
          fit
        </Button>
        <Button
          size="sm"
          variant={trailsOn ? "primary" : "default"}
          aria-pressed={trailsOn}
          onClick={() => setTrailsOn((on) => !on)}
        >
          trails
        </Button>
        <Button size="sm" onClick={resetView}>
          reset view
        </Button>
      </div>
    </div>
  );
}

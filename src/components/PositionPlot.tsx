import { useEffect, useMemo, useRef, useState } from "react";
import * as THREE from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import type { SourceSnapshot, TrackerData, TrackGuide } from "../types.ts";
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
const NO_GUIDES: TrackGuide[] = []; // stable identity for the default prop

/** How far guide lines sink toward the background — dimmer than the dots. */
const GUIDE_FADE = 0.55;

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

interface GuideLabel {
  key: string;
  text: string;
  x: number;
  y: number;
  z: number;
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
  guideColor: THREE.Color;
  guideGroup: THREE.Group;
  endpoints: THREE.InstancedMesh;
  endpointGeometry: THREE.BufferGeometry;
  endpointMaterial: THREE.MeshBasicMaterial;
  guideLabels: GuideLabel[];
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
  // Divisions capped: the ± m input is unbounded, and a typed 200 would
  // otherwise rebuild 400 lines on every range change.
  handle.grid = new THREE.GridHelper(
    handle.rangeM * 2,
    Math.min(Math.round(handle.rangeM * 2), 40),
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
  // Guides are scenery, not data: sink them well toward the background so a
  // dot sitting on the track still reads as the brighter thing.
  handle.guideColor.set(readToken(el, "--color-accent")).lerp(background, GUIDE_FADE);
  handle.guideGroup.traverse((object) => {
    const material = (object as THREE.Line).material as THREE.LineBasicMaterial | undefined;
    if (material?.color) material.color.copy(handle.guideColor);
  });
  handle.endpointMaterial.color.copy(handle.guideColor);
  handle.palette = PALETTE_TOKENS.map((token) => new THREE.Color(readToken(el, token)));
  // Stale dots fade toward the background rather than using per-instance alpha.
  handle.paletteStale = handle.palette.map((c) => c.clone().lerp(background, 0.75));
}

/** Dispose every guide line and empty the group. */
function clearGuides(handle: SceneHandle) {
  for (const child of [...handle.guideGroup.children]) {
    const line = child as THREE.Line;
    handle.guideGroup.remove(line);
    line.geometry.dispose();
    (line.material as THREE.Material).dispose();
  }
  handle.endpoints.count = 0;
  handle.guideLabels = [];
}

/**
 * Draw the configured tracks as dim polylines with a marker at every vertex,
 * and precompute the endpoint labels for linear tracks.
 *
 * Rebuild, not update: guides change only when the config does. The marker
 * mesh is sized to the total vertex count (regrown only when too small); its
 * geometry and material are shared and disposed at unmount.
 */
function buildGuides(handle: SceneHandle, guides: TrackGuide[]) {
  clearGuides(handle);

  const drawn = guides.filter((guide) => guide.points.length >= 2);
  const total = drawn.reduce((sum, guide) => sum + guide.points.length, 0);
  if (total > handle.endpoints.instanceMatrix.count) {
    handle.scene.remove(handle.endpoints);
    handle.endpoints.dispose();
    handle.endpoints = new THREE.InstancedMesh(
      handle.endpointGeometry,
      handle.endpointMaterial,
      total,
    );
    handle.endpoints.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    handle.endpoints.count = 0;
    handle.scene.add(handle.endpoints);
  }

  const matrix = new THREE.Matrix4();
  const labels: GuideLabel[] = [];
  let markers = 0;
  for (const guide of drawn) {
    const positions = new Float32Array(guide.points.length * 3);
    guide.points.forEach((point, i) => positions.set(point, i * 3));
    const geometry = new THREE.BufferGeometry();
    geometry.setAttribute("position", new THREE.BufferAttribute(positions, 3));
    const material = new THREE.LineBasicMaterial({ color: handle.guideColor });
    const line = new THREE.Line(geometry, material);
    line.frustumCulled = false;
    handle.guideGroup.add(line);

    guide.points.forEach((point, i) => {
      matrix.setPosition(point[0], point[1], point[2]);
      handle.endpoints.setMatrixAt(markers, matrix);
      markers += 1;
      // Only a linear track's two ends need a number; a linear track runs
      // along one axis, so the largest-magnitude component carries it.
      if (guide.kind === "linear") {
        const along = point.reduce((a, b) => (Math.abs(b) > Math.abs(a) ? b : a), 0);
        labels.push({
          key: `g:${guide.id}:${i}`,
          text: along.toFixed(2),
          x: point[0],
          y: point[1],
          z: point[2],
        });
      }
    });
  }
  handle.endpoints.count = markers;
  handle.endpoints.instanceMatrix.needsUpdate = true;
  handle.guideLabels = labels;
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

export function PositionPlot({
  sources,
  guides = NO_GUIDES,
}: {
  sources: SourceSnapshot[];
  guides?: TrackGuide[];
}) {
  const containerRef = useRef<HTMLDivElement>(null);
  const labelLayerRef = useRef<HTMLDivElement>(null);
  const handleRef = useRef<SceneHandle | null>(null);
  const flatRef = useRef<FlatTracker[]>([]);
  const rangeRef = useRef(5);
  const trailsOnRef = useRef(false);
  const [rangeM, setRangeM] = useState(5);
  const [autoRange, setAutoRange] = useState(true);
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

  // Auto mode sizes the frustum to the largest guide coordinate, known without
  // sampling, so it is right before the first packet arrives. With no guides
  // auto mode leaves the range alone. `fit` also counts live tracker positions
  // (see fitRange).
  const guideExtent = useMemo(() => {
    let extent = 0;
    for (const guide of guides) {
      for (const point of guide.points) {
        extent = Math.max(extent, Math.abs(point[0]), Math.abs(point[1]), Math.abs(point[2]));
      }
    }
    return extent;
  }, [guides]);
  const fittedRange = Math.max(5, Math.ceil(guideExtent * 1.05));
  const hasGuides = guides.length > 0;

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

    // Reference tracks: the path the motion is configured to trace. Without
    // one there is nothing in the scene to judge "it doesn't reach the end"
    // against. Rebuilt in an effect when the config changes, never per frame.
    const guideGroup = new THREE.Group();
    scene.add(guideGroup);

    const endpointGeometry = new THREE.SphereGeometry(0.12, 12, 8);
    const endpointMaterial = new THREE.MeshBasicMaterial();
    const endpoints = new THREE.InstancedMesh(endpointGeometry, endpointMaterial, 1);
    endpoints.instanceMatrix.setUsage(THREE.DynamicDrawUsage);
    endpoints.count = 0;
    scene.add(endpoints);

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
      guideColor: new THREE.Color(),
      guideGroup,
      endpoints,
      endpointGeometry,
      endpointMaterial,
      guideLabels: [],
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
      if (label.textContent !== text) label.textContent = text;
      if (label.className !== className) label.className = className;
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

      // Linear-track endpoint labels, precomputed in buildGuides. Keys must
      // join `seen` or the prune below deletes them every frame.
      const guideLabels = handle.guideLabels;
      for (let i = 0; i < guideLabels.length; i += 1) {
        const g = guideLabels[i];
        seen.add(g.key);
        positionLabel(g.key, g.text, world.set(g.x, g.y, g.z), styles.axisLabel);
      }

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
      clearGuides(handle);
      scene.remove(handle.endpoints);
      handle.endpoints.dispose();
      endpointGeometry.dispose();
      endpointMaterial.dispose();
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

  // Guides change only when the server config does; `guides` keeps its
  // identity between polls, so this rebuilds on config edits only. Declared
  // after the setup effect, so the handle exists on first mount.
  useEffect(() => {
    const handle = handleRef.current;
    if (handle) buildGuides(handle, guides);
  }, [guides]);

  // Auto mode follows the guide extent, but only while there are guides.
  useEffect(() => {
    if (autoRange && hasGuides) setRangeM(fittedRange);
  }, [autoRange, hasGuides, fittedRange]);

  // Range changes rebuild the frustum + grid.
  useEffect(() => {
    const handle = handleRef.current;
    const container = containerRef.current;
    if (handle && container) {
      applyRange(handle, rangeM, container.clientWidth, container.clientHeight);
    }
  }, [rangeM]);

  const resetView = () => handleRef.current?.controls.reset();

  // Fit to the guide points and the current live positions. If the live
  // positions are what set the range (or there are no guides), leave auto mode
  // off so the auto effect cannot shrink it back; otherwise follow the guides.
  const fitRange = () => {
    let liveExtent = 0;
    for (const { tracker } of flatRef.current) {
      for (const coord of tracker.position) liveExtent = Math.max(liveExtent, Math.abs(coord));
    }
    if (hasGuides && liveExtent <= guideExtent) {
      setRangeM(fittedRange);
      setAutoRange(true);
      return;
    }
    const extent = Math.max(liveExtent, guideExtent);
    setRangeM(Math.max(1, Math.ceil(extent * 1.05)));
    setAutoRange(false);
  };

  const hasTrackers = sources.some((source) => source.trackers.length > 0);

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
            if (Number.isNaN(value) || value <= 0) return;
            // A typed range is a deliberate choice; stop following the config.
            setAutoRange(false);
            setRangeM(value);
          }}
        />
        <Button
          size="sm"
          variant={autoRange ? "primary" : "default"}
          aria-pressed={autoRange}
          onClick={fitRange}
          disabled={!hasGuides && !hasTrackers}
        >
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

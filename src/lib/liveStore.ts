import { useSyncExternalStore } from "react";
import type { Vec3 } from "../types.ts";

/**
 * Live tracker positions outside React state.
 *
 * The 30 Hz poll publishes here and only the per-tracker readouts
 * (useLivePosition) re-render. Routing this through useState re-rendered
 * every TrackerEditor — and re-rendering Radix sliders at 30 Hz leaks
 * WebContent memory at ~MB/s inside WebKit (macOS WKWebView).
 */
const positions = new Map<number, Vec3>();
const listeners = new Set<() => void>();

export function publishLivePositions(next: ReadonlyMap<number, Vec3>) {
  positions.clear();
  for (const [id, position] of next) positions.set(id, position);
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useLivePosition(id: number): Vec3 | undefined {
  return useSyncExternalStore(subscribe, () => positions.get(id));
}

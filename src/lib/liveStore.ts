import { useSyncExternalStore } from "react";
import type { LiveTracker } from "../types.ts";

/**
 * Live tracker samples outside React state.
 *
 * The 30 Hz poll publishes here and only the per-tracker readouts
 * (useLiveTracker) re-render. Routing this through useState re-rendered
 * every TrackerEditor — and re-rendering Radix sliders at 30 Hz leaks
 * WebContent memory at ~MB/s inside WebKit (macOS WKWebView).
 */
const samples = new Map<number, LiveTracker>();
const listeners = new Set<() => void>();

export function publishLiveTrackers(next: readonly LiveTracker[]) {
  samples.clear();
  for (const tracker of next) samples.set(tracker.id, tracker);
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function useLiveTracker(id: number): LiveTracker | undefined {
  return useSyncExternalStore(subscribe, () => samples.get(id));
}

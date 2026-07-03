import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { typedListen } from "../lib/events.ts";
import { publishLivePositions } from "../lib/liveStore.ts";
import { usePoll } from "./usePoll.ts";
import type {
  LiveTracker,
  ServerConfig,
  ServerStatus,
  TrackerConfig,
  Vec3,
} from "../types.ts";

export function useServer() {
  const [status, setStatus] = useState<ServerStatus>({ running: false, error: null });
  const [config, setConfig] = useState<ServerConfig | null>(null);

  useEffect(() => {
    invoke<ServerStatus>("get_server_status").then(setStatus).catch(console.error);
    invoke<ServerConfig>("get_server_config").then(setConfig).catch(console.error);

    const unlistenStatus = typedListen<ServerStatus>("server-status", setStatus);
    return () => {
      unlistenStatus.then((fn) => fn());
    };
  }, []);

  // Live positions are polled, not pushed — see usePoll. They go to the
  // liveStore, NOT React state: state here would re-render every
  // TrackerEditor (sliders/selects) at 30 Hz, which leaks WebKit memory.
  usePoll(
    async () => {
      const trackers = await invoke<LiveTracker[]>("get_live_positions");
      publishLivePositions(new Map(trackers.map((t) => [t.id, t.position])));
    },
    33,
    status.running,
  );

  const start = useCallback(async () => {
    try {
      await invoke("start_server");
    } catch (e) {
      setStatus({ running: false, error: String(e) });
    }
  }, []);

  const stop = useCallback(async () => {
    try {
      await invoke("stop_server");
      publishLivePositions(new Map());
    } catch (e) {
      setStatus((s) => ({ ...s, error: String(e) }));
    }
  }, []);

  const updateTrackers = useCallback(async (trackers: TrackerConfig[]) => {
    setConfig((c) => (c ? { ...c, trackers } : c));
    try {
      await invoke("update_trackers", { trackers });
    } catch (e) {
      setStatus((s) => ({ ...s, error: String(e) }));
      // Re-hydrate: the backend rejected the change.
      invoke<ServerConfig>("get_server_config").then(setConfig).catch(console.error);
    }
  }, []);

  const setTrackerPosition = useCallback(async (id: number, position: Vec3) => {
    setConfig((c) =>
      c
        ? {
            ...c,
            trackers: c.trackers.map((t) => (t.id === id ? { ...t, position } : t)),
          }
        : c,
    );
    try {
      await invoke("set_tracker_position", { id, position });
    } catch (e) {
      console.error(e);
    }
  }, []);

  const setSystemName = useCallback(async (name: string) => {
    setConfig((c) => (c ? { ...c, systemName: name } : c));
    try {
      await invoke("set_system_name", { name });
    } catch (e) {
      console.error(e);
    }
  }, []);

  return {
    status,
    config,
    start,
    stop,
    updateTrackers,
    setTrackerPosition,
    setSystemName,
  };
}

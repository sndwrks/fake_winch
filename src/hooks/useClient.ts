import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import { typedListen } from "../lib/events.ts";
import { usePoll } from "./usePoll.ts";
import type { ClientSnapshot, ClientStatus } from "../types.ts";

export function useClient() {
  const [status, setStatus] = useState<ClientStatus>({ running: false, error: null });
  const [snapshot, setSnapshot] = useState<ClientSnapshot | null>(null);

  useEffect(() => {
    invoke<ClientStatus>("get_client_status").then(setStatus).catch(console.error);

    const unlistenStatus = typedListen<ClientStatus>("client-status", setStatus);
    return () => {
      unlistenStatus.then((fn) => fn());
    };
  }, []);

  // Snapshots are polled, not pushed — see usePoll.
  usePoll(
    async () => {
      setSnapshot(await invoke<ClientSnapshot | null>("get_client_snapshot"));
    },
    33,
    status.running,
  );

  const start = useCallback(async () => {
    try {
      await invoke("start_client");
    } catch (e) {
      setStatus({ running: false, error: String(e) });
    }
  }, []);

  const stop = useCallback(async () => {
    try {
      await invoke("stop_client");
    } catch (e) {
      setStatus((s) => ({ ...s, error: String(e) }));
    }
  }, []);

  return { status, snapshot, start, stop };
}

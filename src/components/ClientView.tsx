import { invoke } from "@tauri-apps/api/core";
import { useRef, useState } from "react";
import { useClient } from "../hooks/useClient.ts";
import { usePoll } from "../hooks/usePoll.ts";
import { Badge } from "../ui/components/Badge.tsx";
import { Button } from "../ui/components/Button.tsx";
import { PositionPlot } from "./PositionPlot.tsx";
import { TrackerTable } from "./TrackerTable.tsx";
import type { TrackGuide } from "../types.ts";
import styles from "./ClientView.module.css";

export function ClientView() {
  const { status, snapshot, start, stop } = useClient();
  const sources = snapshot?.sources ?? [];
  const totalPps = sources.reduce((sum, s) => sum + s.packetsPerSec, 0);

  // Reference tracks for the plot. Config-derived, so they change only when the
  // server config does: a slow poll, unlike the 33 ms position poll. They
  // describe this app's own server and are empty while it is stopped; a remote
  // source's paths are unknowable. State is set only when the payload changes
  // so `guides` keeps a stable identity between config edits.
  const [guides, setGuides] = useState<TrackGuide[]>([]);
  const guidesJsonRef = useRef("[]");
  usePoll(
    async () => {
      const next = await invoke<TrackGuide[]>("get_track_guides");
      const json = JSON.stringify(next);
      if (json === guidesJsonRef.current) return;
      guidesJsonRef.current = json;
      setGuides(next);
    },
    2000,
    true,
  );

  return (
    <section className={styles.view} aria-label="PSN client">
      <div className={styles.controls}>
        <Button
          variant={status.running ? "danger" : "primary"}
          onClick={status.running ? stop : start}
        >
          {status.running ? "Stop" : "Start"}
        </Button>
        <Button onClick={() => invoke("open_inspector_window").catch(console.error)}>
          inspector
        </Button>
        <span className={styles.meta}>
          {sources.length === 1 && sources[0].systemName ? (
            <code>{sources[0].systemName}</code>
          ) : null}
          {sources.length > 1 ? <code>{sources.length} sources</code> : null}
          {status.running ? <code>{totalPps} pkt/s</code> : null}
        </span>
        <Badge variant={status.running ? "success" : "default"}>
          {status.running ? "listening" : "stopped"}
        </Badge>
      </div>
      {status.error ? <p className={styles.error}>{status.error}</p> : null}

      <div className={styles.content}>
        <div className={styles.table}>
          <TrackerTable sources={sources} />
        </div>
        <PositionPlot sources={sources} guides={guides} />
      </div>
    </section>
  );
}

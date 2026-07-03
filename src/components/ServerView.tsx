import { useServer } from "../hooks/useServer.ts";
import type { TrackerConfig } from "../types.ts";
import { Badge } from "../ui/components/Badge.tsx";
import { Button } from "../ui/components/Button.tsx";
import { Input } from "../ui/components/Input.tsx";
import { Label } from "../ui/components/Label.tsx";
import { TrackerEditor } from "./TrackerEditor.tsx";
import styles from "./ServerView.module.css";

const MAX_TRACKERS = 100;

function nextTrackerId(trackers: TrackerConfig[]): number {
  const used = new Set(trackers.map((t) => t.id));
  let id = 0;
  while (used.has(id)) id += 1;
  return id;
}

export function ServerView() {
  const {
    status,
    config,
    start,
    stop,
    updateTrackers,
    setTrackerPosition,
    setSystemName,
  } = useServer();

  if (!config) {
    return <p className={styles.loading}>Loading…</p>;
  }

  const addTracker = () => {
    const id = nextTrackerId(config.trackers);
    updateTrackers([
      ...config.trackers,
      {
        id,
        name: `tracker ${id + 1}`,
        position: [0, 0, 0],
        motion: { type: "manual" },
        ori: { type: "none" },
        validity: 1,
        dropout: null,
      },
    ]);
  };

  const replaceTracker = (tracker: TrackerConfig) => {
    updateTrackers(config.trackers.map((t) => (t.id === tracker.id ? tracker : t)));
  };

  const removeTracker = (id: number) => {
    updateTrackers(config.trackers.filter((t) => t.id !== id));
  };

  return (
    <section className={styles.view} aria-label="PSN server">
      <div className={styles.controls}>
        <Button
          variant={status.running ? "danger" : "primary"}
          onClick={status.running ? stop : start}
        >
          {status.running ? "Stop" : "Start"}
        </Button>
        <div className={styles.systemName}>
          <Label htmlFor="system-name">System name</Label>
          <Input
            id="system-name"
            value={config.systemName}
            onChange={(e) => setSystemName(e.target.value)}
          />
        </div>
        <Badge className={styles.status} variant={status.running ? "success" : "default"}>
          {status.running ? "transmitting" : "stopped"}
        </Badge>
        <Button onClick={addTracker} disabled={config.trackers.length >= MAX_TRACKERS}>
          + Add tracker
        </Button>
      </div>
      {status.error ? <p className={styles.error}>{status.error}</p> : null}

      <div className={styles.trackers}>
        {config.trackers.map((tracker) => (
          <TrackerEditor
            key={tracker.id}
            tracker={tracker}
            onChange={replaceTracker}
            onPositionChange={setTrackerPosition}
            onRemove={removeTracker}
          />
        ))}
      </div>
    </section>
  );
}

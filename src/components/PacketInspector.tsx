import { invoke } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";
import type { ChunkNode, PacketRecord } from "../types.ts";
import { Button } from "../ui/components/Button.tsx";
import { Label } from "../ui/components/Label.tsx";
import { Switch } from "../ui/components/Switch.tsx";
import { cx } from "../ui/components/cx.ts";
import styles from "./PacketInspector.module.css";

const FETCH_LIMIT = 20;

function ChunkTree({ node, depth = 0 }: { node: ChunkNode; depth?: number }) {
  return (
    <>
      <div className={styles.chunkRow} style={{ paddingLeft: `${depth * 1.25}rem` }}>
        <code className={styles.chunkId}>0x{node.id.toString(16).padStart(4, "0")}</code>
        <span className={styles.chunkName}>{node.name}</span>
        {node.summary ? <code className={styles.chunkSummary}>{node.summary}</code> : null}
        <code className={styles.chunkLen}>{node.dataLen} B</code>
      </div>
      {node.children.map((child, i) => (
        <ChunkTree key={i} node={child} depth={depth + 1} />
      ))}
    </>
  );
}

export function PacketInspector() {
  const [packets, setPackets] = useState<PacketRecord[]>([]);
  // Pinned by capture id, never by list index: the capture log is a 50-packet
  // ring buffer, so an index silently points at a different packet after every
  // refresh. null = follow the newest capture.
  const [pinnedSeq, setPinnedSeq] = useState<number | null>(null);
  const [autoRefresh, setAutoRefresh] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setPackets(await invoke<PacketRecord[]>("get_recent_packets", { limit: FETCH_LIMIT }));
    } catch (e) {
      console.error(e);
    }
  }, []);

  useEffect(() => {
    refresh();
  }, [refresh]);

  useEffect(() => {
    if (!autoRefresh) return;
    const timer = setInterval(refresh, 1000);
    return () => clearInterval(timer);
  }, [autoRefresh, refresh]);

  const current =
    pinnedSeq === null
      ? (packets[0] ?? null)
      : (packets.find((packet) => packet.seq === pinnedSeq) ?? null);
  // A pinned packet falls out of the ring buffer within a second at 60 Hz. Say
  // so rather than sliding a different packet under the cursor.
  const pinnedAgedOut = pinnedSeq !== null && current === null;

  return (
    <div className={styles.inspector}>
      <div className={styles.toolbar}>
        <Button size="sm" onClick={refresh}>
          refresh
        </Button>
        <Label htmlFor="auto-refresh">auto</Label>
        <Switch
          id="auto-refresh"
          checked={autoRefresh}
          aria-label="Auto refresh"
          onCheckedChange={setAutoRefresh}
        />
        {pinnedSeq !== null ? (
          <Button size="sm" onClick={() => setPinnedSeq(null)}>
            follow newest
          </Button>
        ) : null}
        <span className={styles.count}>
          {packets.length > 0 ? `${packets.length} captured (newest first)` : "no packets captured"}
        </span>
      </div>
      {packets.length > 0 ? (
        <div className={styles.panes}>
          <ul className={styles.list} role="list">
            {packets.map((packet) => (
              <li key={packet.seq}>
                <button
                  type="button"
                  className={cx(
                    styles.listItem,
                    packet.seq === current?.seq && styles.listItemActive,
                  )}
                  onClick={() => setPinnedSeq(packet.seq)}
                >
                  <span className={styles.listRoot}>{packet.root}</span>
                  <code className={styles.listMeta}>
                    {packet.size} B · {packet.srcAddr} · {(packet.ageMs / 1000).toFixed(1)} s ago
                  </code>
                </button>
              </li>
            ))}
          </ul>
          {pinnedAgedOut ? (
            <p className={styles.agedOut}>
              the pinned packet has aged out of the {"≤"}50-packet capture buffer — pick
              another, or follow newest
            </p>
          ) : null}
          {current ? (
            <div className={styles.detail}>
              {/* This pane is one ~16 ms sample out of a 0.33 s window. Show its
                  age so it is never mistaken for a live trend. */}
              <div className={styles.detailMeta}>
                <code className={styles.detailRoot}>{current.root}</code>
                <span>{current.size} B</span>
                <span>{current.srcAddr}</span>
                <span>captured {(current.ageMs / 1000).toFixed(2)} s ago</span>
              </div>
              {current.tree ? (
                <div className={styles.tree}>
                  <ChunkTree node={current.tree} />
                </div>
              ) : (
                <p className={styles.undecodable}>packet did not decode</p>
              )}
              <pre className={styles.hex}>{current.hex.join("\n")}</pre>
            </div>
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

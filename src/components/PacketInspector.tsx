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
  const [selected, setSelected] = useState(0);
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

  const current = packets[selected] ?? null;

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
        <span className={styles.count}>
          {packets.length > 0 ? `${packets.length} captured (newest first)` : "no packets captured"}
        </span>
      </div>
      {packets.length > 0 ? (
        <div className={styles.panes}>
          <ul className={styles.list} role="list">
            {packets.map((packet, i) => (
              <li key={i}>
                <button
                  type="button"
                  className={cx(styles.listItem, i === selected && styles.listItemActive)}
                  onClick={() => setSelected(i)}
                >
                  <span className={styles.listRoot}>{packet.root}</span>
                  <code className={styles.listMeta}>
                    {packet.size} B · {packet.srcAddr} · {(packet.ageMs / 1000).toFixed(1)} s ago
                  </code>
                </button>
              </li>
            ))}
          </ul>
          {current ? (
            <div className={styles.detail}>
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

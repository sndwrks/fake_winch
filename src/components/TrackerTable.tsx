import type { SourceSnapshot } from "../types.ts";
import { STALE_AFTER_MS } from "../types.ts";
import { cx } from "../ui/components/cx.ts";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "../ui/components/Table.tsx";
import styles from "./TrackerTable.module.css";

function magnitude(v: [number, number, number] | null): string {
  if (!v) return "—";
  return Math.hypot(v[0], v[1], v[2]).toFixed(2);
}

function age(lastSeenMs: number): string {
  if (lastSeenMs < 1000) return `${lastSeenMs} ms`;
  return `${(lastSeenMs / 1000).toFixed(1)} s`;
}

const num = cx(styles.mono, styles.num);

export function TrackerTable({ sources }: { sources: SourceSnapshot[] }) {
  const showSource = sources.length > 1;
  const columnCount = showSource ? 9 : 8;
  const rows = sources.flatMap((source) =>
    source.trackers.map((tracker) => ({
      source: source.systemName ?? source.addr,
      key: `${source.addr}:${tracker.id}`,
      tracker,
    })),
  );

  return (
    <Table className={styles.fixed} aria-label="Received trackers">
      <TableHeader>
        <TableRow>
          {showSource ? <TableHead className={styles.colSource}>source</TableHead> : null}
          <TableHead className={styles.colId}>id</TableHead>
          <TableHead>name</TableHead>
          <TableHead className={cx(styles.colX, styles.num)}>x</TableHead>
          <TableHead className={cx(styles.colY, styles.num)}>y</TableHead>
          <TableHead className={cx(styles.colZ, styles.num)}>z</TableHead>
          <TableHead className={cx(styles.colV, styles.num)}>|v| m/s</TableHead>
          <TableHead className={cx(styles.colStatus, styles.num)}>status</TableHead>
          <TableHead className={cx(styles.colAge, styles.num)}>age</TableHead>
        </TableRow>
      </TableHeader>
      <TableBody>
        {rows.length === 0 ? (
          <TableRow>
            <TableCell colSpan={columnCount} className={styles.empty}>
              no trackers received
            </TableCell>
          </TableRow>
        ) : (
          rows.map(({ source, key, tracker: t }) => (
            <TableRow key={key} className={t.lastSeenMs > STALE_AFTER_MS ? styles.stale : undefined}>
              {showSource ? <TableCell className={styles.source}>{source}</TableCell> : null}
              <TableCell className={styles.mono}>{t.id}</TableCell>
              <TableCell>{t.name ?? "—"}</TableCell>
              <TableCell className={num}>{t.position[0].toFixed(3)}</TableCell>
              <TableCell className={num}>{t.position[1].toFixed(3)}</TableCell>
              <TableCell className={num}>{t.position[2].toFixed(3)}</TableCell>
              <TableCell className={num}>{magnitude(t.speed)}</TableCell>
              <TableCell className={num}>{t.status?.toFixed(1) ?? "—"}</TableCell>
              <TableCell className={num}>{age(t.lastSeenMs)}</TableCell>
            </TableRow>
          ))
        )}
      </TableBody>
    </Table>
  );
}

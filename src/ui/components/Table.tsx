import type { ComponentProps } from "react";
import { cx } from "./cx.ts";
import styles from "./Table.module.css";

/**
 * Presentational table primitives — the design-system look for tabular data.
 * Data binding (columns → rows) lives in the consumer (the admin app's
 * resourcePage factory composes these). `<Table>` wraps the element in a
 * horizontally-scrolling, bordered container.
 */
export function Table({ className, ...props }: ComponentProps<"table">) {
  return (
    <div className={styles.wrap}>
      <table className={cx(styles.table, className)} {...props} />
    </div>
  );
}

export function TableHeader({ className, ...props }: ComponentProps<"thead">) {
  return <thead className={cx(styles.thead, className)} {...props} />;
}

export function TableBody(props: ComponentProps<"tbody">) {
  return <tbody {...props} />;
}

export function TableRow({ className, ...props }: ComponentProps<"tr">) {
  return <tr className={cx(styles.row, className)} {...props} />;
}

export function TableHead({ className, ...props }: ComponentProps<"th">) {
  return <th className={cx(styles.th, className)} {...props} />;
}

export function TableCell({ className, ...props }: ComponentProps<"td">) {
  return <td className={cx(styles.td, className)} {...props} />;
}

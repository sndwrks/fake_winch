import type { ComponentProps } from "react";
import { Switch as Primitive } from "radix-ui";
import { cx } from "./cx.ts";
import styles from "./Switch.module.css";

export function Switch({ className, ...props }: ComponentProps<typeof Primitive.Root>) {
  return (
    <Primitive.Root className={cx(styles.root, className)} {...props}>
      <Primitive.Thumb className={styles.thumb} />
    </Primitive.Root>
  );
}

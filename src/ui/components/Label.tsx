import type { ComponentProps } from "react";
import { Label as Primitive } from "radix-ui";
import { cx } from "./cx.ts";
import styles from "./Label.module.css";

export function Label({ className, ...props }: ComponentProps<typeof Primitive.Root>) {
  return <Primitive.Root className={cx(styles.label, className)} {...props} />;
}

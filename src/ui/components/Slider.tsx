import type { ComponentProps } from "react";
import { Slider as Primitive } from "radix-ui";
import { cx } from "./cx.ts";
import styles from "./Slider.module.css";

export function Slider({
  className,
  value,
  defaultValue,
  // The accessible name belongs on each thumb (role="slider"), not the root
  // group — pull it out so it reaches the thumbs. Accepts a string (applied to
  // every thumb) or one label per thumb for ranges.
  "aria-label": ariaLabel,
  ...props
}: Omit<ComponentProps<typeof Primitive.Root>, "aria-label"> & {
  "aria-label"?: string | string[];
}) {
  // One thumb per value; fall back to a single thumb when uncontrolled w/o default.
  const thumbCount = (value ?? defaultValue ?? [0]).length;
  return (
    <Primitive.Root
      className={cx(styles.root, className)}
      value={value}
      defaultValue={defaultValue}
      {...props}
    >
      <Primitive.Track className={styles.track}>
        <Primitive.Range className={styles.range} />
      </Primitive.Track>
      {Array.from({ length: thumbCount }, (_unused, i) => (
        <Primitive.Thumb
          key={i}
          className={styles.thumb}
          aria-label={Array.isArray(ariaLabel) ? ariaLabel[i] : ariaLabel}
        />
      ))}
    </Primitive.Root>
  );
}

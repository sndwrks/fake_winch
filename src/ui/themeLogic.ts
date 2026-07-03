/**
 * Pure theme logic — no React, no DOM, no CSS imports — so it is unit-testable
 * with `bun test` and safe to import anywhere. The provider, hook, and toggle
 * live in theme.tsx; these are the primitives both that file and its tests share.
 */

export const THEMES = ["light", "dark", "system"] as const;
export type ThemeChoice = (typeof THEMES)[number];
export type ResolvedTheme = "light" | "dark";

/** localStorage key the provider persists the user's choice under. */
export const THEME_STORAGE_KEY = "fake-winch-theme";

/** Cycle order for a single toggle control: light → dark → system → light. */
export function nextTheme(current: ThemeChoice): ThemeChoice {
  const i = THEMES.indexOf(current);
  // i === -1 (junk) folds to index 0 → "light", a safe default.
  return THEMES[(i + 1) % THEMES.length];
}

/**
 * Collapse a choice to the concrete theme actually written to the document.
 * `system` follows the OS preference, which is passed in so this stays pure.
 */
export function resolveTheme(choice: ThemeChoice, systemPrefersDark: boolean): ResolvedTheme {
  if (choice === "system") return systemPrefersDark ? "dark" : "light";
  return choice;
}

/** Narrow an unknown (e.g. a stored localStorage string) to a valid ThemeChoice. */
export function isThemeChoice(value: unknown): value is ThemeChoice {
  return typeof value === "string" && (THEMES as readonly string[]).includes(value);
}

import {
  createContext,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
  type ReactNode,
} from "react";
import { Button, type ButtonProps } from "./components/Button.tsx";
import { Monitor, Moon, Sun } from "./components/glyphs.tsx";
import { safeStorage } from "./safeStorage.ts";
import {
  isThemeChoice,
  nextTheme,
  resolveTheme,
  THEME_STORAGE_KEY,
  type ResolvedTheme,
  type ThemeChoice,
} from "./themeLogic.ts";

interface ThemeContextValue {
  /** The user's choice — may be "system". */
  theme: ThemeChoice;
  /** The concrete theme actually applied to <html> ("light" | "dark"). */
  resolvedTheme: ResolvedTheme;
  setTheme: (choice: ThemeChoice) => void;
  /** Cycle to the next choice (light → dark → system → light). */
  toggleTheme: () => void;
}

const ThemeContext = createContext<ThemeContextValue | null>(null);

const DARK_QUERY = "(prefers-color-scheme: dark)";

function systemPrefersDark(): boolean {
  return typeof window !== "undefined" && window.matchMedia(DARK_QUERY).matches;
}

/**
 * Owns the user's theme choice, persists it to localStorage, and writes the
 * resolved `data-theme` onto <html> — the token swap in tokens.css does the
 * rest. While the choice is "system" it follows OS preference changes live.
 */
export function ThemeProvider({
  children,
  defaultTheme = "system",
}: {
  children: ReactNode;
  defaultTheme?: ThemeChoice;
}) {
  const [theme, setThemeState] = useState<ThemeChoice>(() => {
    const stored = safeStorage.get(THEME_STORAGE_KEY);
    return isThemeChoice(stored) ? stored : defaultTheme;
  });
  const [resolvedTheme, setResolvedTheme] = useState<ResolvedTheme>(() =>
    resolveTheme(theme, systemPrefersDark()),
  );

  useEffect(() => {
    safeStorage.set(THEME_STORAGE_KEY, theme);

    const apply = () => {
      const resolved = resolveTheme(theme, systemPrefersDark());
      setResolvedTheme(resolved);
      document.documentElement.setAttribute("data-theme", resolved);
    };
    apply();

    // Only track the OS while the user is on "system".
    if (theme !== "system") return;
    const mql = window.matchMedia(DARK_QUERY);
    mql.addEventListener("change", apply);
    return () => mql.removeEventListener("change", apply);
  }, [theme]);

  const setTheme = useCallback((choice: ThemeChoice) => setThemeState(choice), []);
  const toggleTheme = useCallback(() => setThemeState((c) => nextTheme(c)), []);

  const value = useMemo<ThemeContextValue>(
    () => ({ theme, resolvedTheme, setTheme, toggleTheme }),
    [theme, resolvedTheme, setTheme, toggleTheme],
  );

  return <ThemeContext.Provider value={value}>{children}</ThemeContext.Provider>;
}

export function useTheme(): ThemeContextValue {
  const ctx = useContext(ThemeContext);
  if (!ctx) throw new Error("useTheme must be used within a ThemeProvider");
  return ctx;
}

const GLYPH: Record<ThemeChoice, (props: { "aria-hidden"?: boolean }) => ReactNode> = {
  light: Sun,
  dark: Moon,
  system: Monitor,
};

export interface ThemeToggleProps extends Omit<ButtonProps, "onClick" | "children"> {
  /**
   * Accessible labels per choice, passed in already-translated — the kit stays
   * string-free (the app owns i18next). When omitted, fall back to a plain
   * `aria-label` prop. One of the two is required for an accessible name.
   */
  labels?: Record<ThemeChoice, string>;
}

/** An icon button that cycles the theme; the glyph reflects the current choice. */
export function ThemeToggle({ labels, "aria-label": ariaLabel, ...props }: ThemeToggleProps) {
  const { theme, toggleTheme } = useTheme();
  const Glyph = GLYPH[theme];
  const label = labels?.[theme] ?? ariaLabel;
  return (
    <Button
      variant="ghost"
      size="icon"
      onClick={toggleTheme}
      aria-label={label}
      title={label}
      {...props}
    >
      <Glyph aria-hidden />
    </Button>
  );
}

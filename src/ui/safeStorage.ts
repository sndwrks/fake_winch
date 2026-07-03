// Resilient localStorage access. A browser with storage blocked (Safari private
// mode under some settings, enterprise lock-down) throws even on a read, which
// would otherwise crash any component that touches localStorage at mount. These
// helpers swallow that and the SSR case, so callers never have to guard.
export const safeStorage = {
  get(key: string): string | null {
    try {
      if (typeof window === 'undefined') return null;
      return window.localStorage.getItem(key);
    } catch {
      return null;
    }
  },
  set(key: string, value: string): void {
    try {
      if (typeof window === 'undefined') return;
      window.localStorage.setItem(key, value);
    } catch {
      // storage blocked or full — UI preference persistence is best-effort.
    }
  },
  remove(key: string): void {
    try {
      if (typeof window === 'undefined') return;
      window.localStorage.removeItem(key);
    } catch {
      // ignore
    }
  },
};

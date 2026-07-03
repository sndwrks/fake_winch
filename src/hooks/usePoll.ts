import { useEffect, useRef } from "react";

/**
 * Call `fn` every `ms` while `active` and the document is visible.
 *
 * High-rate data comes to the UI by polling invoke() rather than Tauri
 * events: event delivery leaks webview memory (tauri-apps/tauri#12724).
 * An in-flight guard keeps a slow call from stacking the next tick.
 */
export function usePoll(fn: () => Promise<void>, ms: number, active: boolean) {
  const fnRef = useRef(fn);
  fnRef.current = fn;

  useEffect(() => {
    if (!active) return;
    let id: ReturnType<typeof setInterval> | null = null;
    let inFlight = false;

    const tick = () => {
      if (inFlight) return;
      inFlight = true;
      fnRef
        .current()
        .catch(console.error)
        .finally(() => {
          inFlight = false;
        });
    };

    const arm = () => {
      if (id === null && !document.hidden) {
        tick();
        id = setInterval(tick, ms);
      }
    };
    const disarm = () => {
      if (id !== null) {
        clearInterval(id);
        id = null;
      }
    };
    const onVisibility = () => (document.hidden ? disarm() : arm());

    document.addEventListener("visibilitychange", onVisibility);
    arm();
    return () => {
      document.removeEventListener("visibilitychange", onVisibility);
      disarm();
    };
  }, [ms, active]);
}

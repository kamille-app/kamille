import { useEffect, useState } from "react";
import { localToday } from "@/lib/tasks/view";

/** Milliseconds from `now` until the next local midnight. */
export function msUntilNextLocalMidnight(now = new Date()): number {
  const next = new Date(now);
  next.setHours(24, 0, 0, 0);
  return next.getTime() - now.getTime();
}

/**
 * The browser's local calendar day, `YYYY-MM-DD`. It updates at the next
 * local midnight and when the tab is shown, focused, or restored, because
 * timers do not fire reliably while a laptop sleeps. The same string is
 * returned while the day has not changed, so callers do not re-render.
 */
export function useLocalToday(): string {
  const [today, setToday] = useState(() => localToday());

  useEffect(() => {
    let timer = 0;

    const sync = () => {
      const next = localToday();
      setToday((current) => (current === next ? current : next));
    };

    const schedule = () => {
      window.clearTimeout(timer);
      timer = window.setTimeout(() => {
        sync();
        schedule();
      }, msUntilNextLocalMidnight());
    };

    const onVisible = () => {
      if (document.visibilityState === "visible") {
        sync();
      }
    };

    sync();
    schedule();
    document.addEventListener("visibilitychange", onVisible);
    window.addEventListener("focus", sync);
    window.addEventListener("pageshow", sync);
    return () => {
      window.clearTimeout(timer);
      document.removeEventListener("visibilitychange", onVisible);
      window.removeEventListener("focus", sync);
      window.removeEventListener("pageshow", sync);
    };
  }, []);

  return today;
}

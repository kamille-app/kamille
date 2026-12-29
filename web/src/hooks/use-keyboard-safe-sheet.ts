import { type CSSProperties, useEffect, useState } from "react";

/**
 * Keeps the phone sheet above the on-screen keyboard: it sits on the
 * visible part of the page and scrolls the field in use into view.
 */
export function useKeyboardSafeSheet(
  active: boolean
): CSSProperties | undefined {
  const [inset, setInset] = useState<{ bottom: number; height: number }>();
  useEffect(() => {
    const viewport = window.visualViewport;
    if (!(active && viewport)) {
      return;
    }
    const update = () =>
      setInset({
        bottom: Math.max(
          0,
          window.innerHeight - viewport.height - viewport.offsetTop
        ),
        height: viewport.height,
      });
    update();
    viewport.addEventListener("resize", update);
    viewport.addEventListener("scroll", update);
    return () => {
      viewport.removeEventListener("resize", update);
      viewport.removeEventListener("scroll", update);
    };
  }, [active]);
  if (!(active && inset)) {
    return undefined;
  }
  return {
    bottom: inset.bottom,
    maxHeight: Math.max(240, inset.height - 12),
  };
}

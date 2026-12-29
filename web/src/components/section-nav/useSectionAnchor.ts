import { useEffect } from "react";

const HIGHLIGHT = [
  "ring-2",
  "ring-primary/60",
  "ring-offset-2",
  "ring-offset-background",
];
const FOCUSABLE_CONTROLS =
  'button, [role="switch"], [role="combobox"], [role="radio"], input[type="radio"], input[type="checkbox"]';

/**
 * When the URL carries a hash (from a search result), scroll the matching
 * row into view and highlight it for a moment. Pages load their data after
 * the route renders, so this waits briefly for the element.
 */
export function useSectionAnchor(hash: string, pathname: string) {
  useEffect(() => {
    if (!hash || typeof document === "undefined") {
      return;
    }

    let cancelled = false;
    let attempts = 0;
    let clearTimer: ReturnType<typeof setTimeout> | undefined;
    let retryTimer: ReturnType<typeof setTimeout> | undefined;

    const tryJump = () => {
      if (cancelled) {
        return;
      }
      const element = document.getElementById(decodeURIComponent(hash));
      if (!element) {
        attempts += 1;
        if (attempts < 30) {
          retryTimer = setTimeout(tryJump, 100);
        }
        return;
      }

      const target = element.closest<HTMLElement>("[data-setting]") ?? element;
      target.scrollIntoView({ behavior: "smooth", block: "center" });
      if (element.matches(FOCUSABLE_CONTROLS)) {
        element.focus({ preventScroll: true });
      }
      target.classList.add("rounded-xl", ...HIGHLIGHT);
      clearTimer = setTimeout(() => {
        target.classList.remove(...HIGHLIGHT);
      }, 2000);
    };

    tryJump();

    return () => {
      cancelled = true;
      clearTimeout(retryTimer);
      clearTimeout(clearTimer);
    };
  }, [hash, pathname]);
}

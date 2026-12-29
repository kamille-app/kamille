import {
  useEffect,
  useRef,
  useState,
  type FocusEvent,
  type PointerEvent,
} from "react";

/** How long each sample stays up. The bar animation is the only clock. */
export const sampleRotationMs = {
  week: 6_000,
} as const;

const HOVER_QUERY = "(hover: hover) and (pointer: fine)";
const MOTION_QUERY = "(prefers-reduced-motion: reduce)";

function canHover() {
  return (
    typeof window.matchMedia === "function" &&
    window.matchMedia(HOVER_QUERY).matches
  );
}

function reallyOnScreen(entry: IntersectionObserverEntry) {
  if (!entry.isIntersecting) return false;
  const box = entry.boundingClientRect.height;
  const seen = entry.intersectionRect.height;
  if (box > 0) return seen >= Math.min(box * 0.5, 220);
  return entry.intersectionRatio >= 0.5;
}

/**
 * Cycles `count` items while the card is on screen and the tab is visible.
 * The CSS fill animation is the timer: its end advances the item, so the bar
 * and the content cannot drift. A pick stops the cycle for the rest of the visit.
 */
export function useSampleRotation(count: number, durationMs: number) {
  const [index, setIndex] = useState(0);
  const [stopped, setStopped] = useState(false);
  const [reduced, setReduced] = useState(false);
  const [onScreen, setOnScreen] = useState(false);
  const [tabVisible, setTabVisible] = useState(true);
  const [hovering, setHovering] = useState(false);
  const [keyboardHold, setKeyboardHold] = useState(false);
  const [armed, setArmed] = useState(false);
  const [card, setCard] = useState<HTMLDivElement | null>(null);
  const lastTouch = useRef(0);

  const playing =
    !reduced &&
    !stopped &&
    onScreen &&
    tabVisible &&
    !hovering &&
    !keyboardHold;

  const playingRef = useRef(playing);
  playingRef.current = playing;

  useEffect(() => {
    if (typeof window.matchMedia !== "function") return;
    const media = window.matchMedia(MOTION_QUERY);
    const sync = () => setReduced(media.matches);
    sync();
    media.addEventListener("change", sync);
    return () => media.removeEventListener("change", sync);
  }, []);

  useEffect(() => {
    const sync = () => setTabVisible(document.visibilityState === "visible");
    sync();
    document.addEventListener("visibilitychange", sync);
    return () => document.removeEventListener("visibilitychange", sync);
  }, []);

  useEffect(() => {
    if (!card || stopped || reduced) return;
    if (typeof IntersectionObserver === "undefined") return;
    let observer: IntersectionObserver;
    try {
      observer = new IntersectionObserver(
        (entries) => {
          const entry = entries[0];
          if (entry) setOnScreen(reallyOnScreen(entry));
        },
        { threshold: [0, 0.25, 0.5, 0.75, 1] }
      );
    } catch {
      return;
    }
    observer.observe(card);
    return () => observer.disconnect();
  }, [card, reduced, stopped]);

  useEffect(() => {
    if (playing) setArmed(true);
  }, [playing]);

  function choose(next: number) {
    setStopped(true);
    setIndex(((next % count) + count) % count);
  }

  function onCycleEnd() {
    if (!playingRef.current) return;
    setIndex((current) => (current + 1) % count);
  }

  function onPointerEnter(event: PointerEvent<HTMLDivElement>) {
    if (event.pointerType === "touch") {
      lastTouch.current = Date.now();
      setHovering(false);
      return;
    }
    if (event.pointerType !== "mouse" && event.pointerType !== "pen") return;
    if (Date.now() - lastTouch.current < 800) return;
    if (!canHover()) return;
    setHovering(true);
  }

  function onPointerLeave() {
    setHovering(false);
  }

  return {
    index,
    live: stopped || reduced ? ("polite" as const) : ("off" as const),
    choose,
    cardRef: setCard,
    cardProps: {
      onPointerEnter,
      onPointerLeave,
      onPointerCancel: onPointerLeave,
      onFocus: (event: FocusEvent<HTMLDivElement>) => {
        const target = event.target;
        setKeyboardHold(
          target instanceof HTMLElement && target.matches(":focus-visible")
        );
      },
      onBlur: (event: FocusEvent<HTMLDivElement>) => {
        const next = event.relatedTarget;
        if (next instanceof Node && event.currentTarget.contains(next)) return;
        setKeyboardHold(false);
      },
    },
    bar: {
      durationMs,
      cycleKey: index,
      animate: armed && !reduced && !stopped,
      paused: armed && !reduced && !stopped && !playing,
      stopped,
      onCycleEnd,
    },
  };
}

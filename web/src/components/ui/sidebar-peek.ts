import * as React from "react";

/** How long the pointer rests on the rail before the sidebar opens. */
export const SIDEBAR_HOVER_OPEN_DELAY_MS = 450;
/** How long after the pointer leaves before the sidebar closes again. */
export const SIDEBAR_HOVER_CLOSE_DELAY_MS = 250;
/** The width transition; the sidebar stays above the page while it runs. */
const SIDEBAR_LOWER_DELAY_MS = 200;

const INTERACTIVE = "a, button, input, select, textarea, [role=button]";

/**
 * "open" while the sidebar is open on top of the page; "closing" while it
 * narrows back to the rail, still above the page; null otherwise.
 */
export type SidebarPeek = "open" | "closing" | null;

export type SidebarPeekHandlers = {
  onPointerEnter: (event: React.PointerEvent<HTMLElement>) => void;
  onPointerMove: (event: React.PointerEvent<HTMLElement>) => void;
  onPointerLeave: (event: React.PointerEvent<HTMLElement>) => void;
  onPointerDown: (event: React.PointerEvent<HTMLElement>) => void;
  onFocus: (event: React.FocusEvent<HTMLElement>) => void;
  onBlur: (event: React.FocusEvent<HTMLElement>) => void;
};

function matches(element: Element | null, selector: string): boolean {
  if (!element) {
    return false;
  }
  try {
    return element.matches(selector);
  } catch {
    return false;
  }
}

/**
 * Opens the collapsed sidebar over the page for a while, without changing
 * the kept state: after a long hover, when keyboard focus moves into the
 * rail, or on a tap on an empty part of the rail. It closes when the pointer
 * or focus leaves, on Escape, or on a tap outside, but not while the account
 * menu (a portal outside the sidebar) is open.
 *
 * Touch input never counts as hover. After the kept sidebar is collapsed
 * with the pointer or focus on it, it does not open again until the pointer
 * leaves and comes back, or focus leaves.
 */
export function useSidebarPeek({
  open,
  enabled,
}: {
  /** The kept state. A kept-open sidebar never peeks. */
  open: boolean;
  /** Off on phones and tablets. */
  enabled: boolean;
}) {
  const [peek, setPeek] = React.useState<SidebarPeek>(null);
  const containerRef = React.useRef<HTMLDivElement | null>(null);
  const openRef = React.useRef(open);
  openRef.current = open;
  const enabledRef = React.useRef(enabled);
  enabledRef.current = enabled;

  const peeking = React.useRef(false);
  const pointerInside = React.useRef(false);
  const focusInside = React.useRef(false);
  const menuOpen = React.useRef(false);
  /** Keyboard focus was in the sidebar when the account menu opened. */
  const menuOpenedFromKeyboard = React.useRef(false);
  /**
   * The menu, opened with the mouse, has just closed and hands focus back
   * to its trigger. That is not someone tabbing into the sidebar.
   */
  const ignoreReturnedFocus = React.useRef(false);
  const ignoreReturnedFocusTimer = React.useRef<number | undefined>(undefined);
  const hoverSuppressed = React.useRef(false);
  /**
   * Where the open sidebar was when hover was suppressed. Collapsing shrinks
   * the sidebar out from under the pointer, which the browser reports as the
   * pointer leaving; only leaving this area counts.
   */
  const suppressedArea = React.useRef<DOMRect | null>(null);
  /** The last mouse position anywhere on the page. */
  const lastPointer = React.useRef<{ x: number; y: number } | null>(null);
  const focusSuppressed = React.useRef(false);
  const openTimer = React.useRef<number | undefined>(undefined);
  const closeTimer = React.useRef<number | undefined>(undefined);
  const lowerTimer = React.useRef<number | undefined>(undefined);

  const clearOpenTimer = React.useCallback(() => {
    window.clearTimeout(openTimer.current);
    openTimer.current = undefined;
  }, []);
  const clearCloseTimer = React.useCallback(() => {
    window.clearTimeout(closeTimer.current);
    closeTimer.current = undefined;
  }, []);

  const suppressHover = React.useCallback(() => {
    hoverSuppressed.current = true;
    const area = containerRef.current?.getBoundingClientRect();
    suppressedArea.current = area && area.width > 0 ? area : null;
  }, []);

  /** Lifts the suppression once the pointer is away from the sidebar. */
  const pointerAway = React.useCallback((x: number | null) => {
    const area = suppressedArea.current;
    if (x === null || !area || x < area.left || x > area.right) {
      hoverSuppressed.current = false;
      suppressedArea.current = null;
    }
  }, []);

  const show = React.useCallback(() => {
    clearOpenTimer();
    clearCloseTimer();
    if (openRef.current || !enabledRef.current) {
      return;
    }
    window.clearTimeout(lowerTimer.current);
    peeking.current = true;
    setPeek("open");
  }, [clearOpenTimer, clearCloseTimer]);

  const hide = React.useCallback(() => {
    clearOpenTimer();
    clearCloseTimer();
    if (!peeking.current) {
      return;
    }
    peeking.current = false;
    setPeek("closing");
    window.clearTimeout(lowerTimer.current);
    lowerTimer.current = window.setTimeout(
      () => setPeek((value) => (value === "closing" ? null : value)),
      SIDEBAR_LOWER_DELAY_MS
    );
  }, [clearOpenTimer, clearCloseTimer]);

  /**
   * Whether the pointer is really over the sidebar. A page change runs a view
   * transition whose snapshot covers the page, and the browser reports that
   * as the pointer leaving; so look at where the pointer last was.
   */
  const pointerOverSidebar = React.useCallback(() => {
    const container = containerRef.current;
    if (!container) {
      return false;
    }
    if (matches(container, ":hover")) {
      return true;
    }
    const point = lastPointer.current;
    if (!point || typeof document.elementFromPoint !== "function") {
      return false;
    }
    const element = document.elementFromPoint(point.x, point.y);
    if (element && container.contains(element)) {
      pointerInside.current = true;
      return true;
    }
    return false;
  }, []);

  const shouldStayOpen = React.useCallback(
    () =>
      pointerInside.current ||
      menuOpen.current ||
      focusInside.current ||
      pointerOverSidebar(),
    [pointerOverSidebar]
  );

  const scheduleClose = React.useCallback(() => {
    clearCloseTimer();
    if (!peeking.current) {
      return;
    }
    const check = () => {
      // Wait until a view transition is over to see where the pointer is.
      if (matches(document.documentElement, ":active-view-transition")) {
        closeTimer.current = window.setTimeout(check, 100);
        return;
      }
      closeTimer.current = undefined;
      if (!shouldStayOpen()) {
        hide();
      }
    };
    closeTimer.current = window.setTimeout(check, SIDEBAR_HOVER_CLOSE_DELAY_MS);
  }, [clearCloseTimer, hide, shouldStayOpen]);

  const scheduleOpen = React.useCallback(() => {
    if (
      openRef.current ||
      !enabledRef.current ||
      peeking.current ||
      hoverSuppressed.current ||
      menuOpen.current ||
      openTimer.current !== undefined
    ) {
      return;
    }
    openTimer.current = window.setTimeout(() => {
      openTimer.current = undefined;
      if (pointerInside.current && !hoverSuppressed.current) {
        show();
      }
    }, SIDEBAR_HOVER_OPEN_DELAY_MS);
  }, [show]);

  /**
   * Call when the kept state changes. The peek ends either way; collapsing
   * with the pointer or focus on the sidebar keeps it shut until they leave.
   */
  const keptStateChanged = React.useCallback(
    (nextOpen: boolean) => {
      clearOpenTimer();
      clearCloseTimer();
      window.clearTimeout(lowerTimer.current);
      peeking.current = false;
      setPeek(null);
      if (!nextOpen) {
        if (pointerInside.current || matches(containerRef.current, ":hover")) {
          suppressHover();
        }
        focusSuppressed.current = containerRef.current?.contains(
          document.activeElement
        )
          ? true
          : focusInside.current;
      }
    },
    [clearOpenTimer, clearCloseTimer, suppressHover]
  );

  /** The account menu: the sidebar stays open while it is. */
  const setMenuOpen = React.useCallback(
    (value: boolean) => {
      menuOpen.current = value;
      window.clearTimeout(ignoreReturnedFocusTimer.current);
      if (value) {
        menuOpenedFromKeyboard.current = focusInside.current;
        ignoreReturnedFocus.current = false;
        clearOpenTimer();
        clearCloseTimer();
        return;
      }
      if (!menuOpenedFromKeyboard.current) {
        ignoreReturnedFocus.current = true;
        ignoreReturnedFocusTimer.current = window.setTimeout(() => {
          ignoreReturnedFocus.current = false;
        }, 1000);
      }
      if (peeking.current) {
        scheduleClose();
      }
    },
    [clearOpenTimer, clearCloseTimer, scheduleClose]
  );

  // Escape closes it, unless it was meant for the account menu. (A tooltip
  // that also closes on it does not count.)
  React.useEffect(() => {
    if (peek !== "open") {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (
        event.key !== "Escape" ||
        menuOpen.current ||
        matches(event.target as Element, "[role=menu] *, [role=menu]")
      ) {
        return;
      }
      const container = containerRef.current;
      const active = document.activeElement;
      if (container && active && container.contains(active)) {
        focusSuppressed.current = true;
        // The keep-open button goes away with the peek; keep focus nearby.
        if (matches(active, "[data-peek-only] *, [data-peek-only]")) {
          container.querySelector<HTMLElement>("a[href]")?.focus();
        }
      }
      if (pointerInside.current) {
        suppressHover();
      }
      hide();
    };
    // A tap or click outside closes it.
    const onPointerDown = (event: PointerEvent) => {
      const container = containerRef.current;
      if (
        menuOpen.current ||
        !container ||
        container.contains(event.target as Node)
      ) {
        return;
      }
      hide();
    };
    window.addEventListener("keydown", onKeyDown);
    document.addEventListener("pointerdown", onPointerDown);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      document.removeEventListener("pointerdown", onPointerDown);
    };
  }, [peek, hide, suppressHover]);

  // After a collapse or Escape with the pointer on the sidebar, hover opens
  // it again only once the pointer has been away from where it was.
  React.useEffect(() => {
    const onMove = (event: PointerEvent) => {
      if (event.pointerType === "touch") {
        return;
      }
      lastPointer.current = { x: event.clientX, y: event.clientY };
      if (hoverSuppressed.current) {
        pointerAway(event.clientX);
      }
    };
    // The pointer left the window.
    const onOut = (event: PointerEvent) => {
      if (event.relatedTarget !== null) {
        return;
      }
      lastPointer.current = null;
      if (hoverSuppressed.current) {
        pointerAway(null);
      }
    };
    document.addEventListener("pointermove", onMove, { passive: true });
    document.documentElement.addEventListener("pointerleave", onOut);
    return () => {
      document.removeEventListener("pointermove", onMove);
      document.documentElement.removeEventListener("pointerleave", onOut);
    };
  }, [pointerAway]);

  // Phones and tablets have no rail.
  React.useEffect(() => {
    if (!enabled) {
      keptStateChanged(true);
      pointerInside.current = false;
      focusInside.current = false;
    }
  }, [enabled, keptStateChanged]);

  React.useEffect(
    () => () => {
      window.clearTimeout(openTimer.current);
      window.clearTimeout(closeTimer.current);
      window.clearTimeout(lowerTimer.current);
      window.clearTimeout(ignoreReturnedFocusTimer.current);
    },
    []
  );

  const handlers = React.useMemo<SidebarPeekHandlers>(
    () => ({
      onPointerEnter: (event) => {
        if (event.pointerType === "touch") {
          return;
        }
        pointerInside.current = true;
        clearCloseTimer();
        scheduleOpen();
      },
      onPointerMove: (event) => {
        if (event.pointerType === "touch") {
          return;
        }
        pointerInside.current = true;
        clearCloseTimer();
        scheduleOpen();
      },
      onPointerLeave: (event) => {
        if (event.pointerType === "touch") {
          return;
        }
        pointerInside.current = false;
        lastPointer.current = { x: event.clientX, y: event.clientY };
        pointerAway(event.clientX);
        clearOpenTimer();
        scheduleClose();
      },
      onPointerDown: (event) => {
        if (
          event.pointerType !== "touch" ||
          openRef.current ||
          peeking.current
        ) {
          return;
        }
        const target = event.target as Element;
        if (target.closest(INTERACTIVE)) {
          return;
        }
        show();
      },
      onFocus: (event) => {
        if (
          ignoreReturnedFocus.current &&
          matches(event.target, "[aria-haspopup=menu]")
        ) {
          ignoreReturnedFocus.current = false;
          focusInside.current = false;
          return;
        }
        if (!matches(event.target, ":focus-visible")) {
          focusInside.current = false;
          return;
        }
        focusInside.current = true;
        clearCloseTimer();
        if (!focusSuppressed.current && !openRef.current) {
          show();
        }
      },
      onBlur: (event) => {
        const next = event.relatedTarget as Node | null;
        if (next && event.currentTarget.contains(next)) {
          return;
        }
        focusInside.current = false;
        focusSuppressed.current = false;
        scheduleClose();
      },
    }),
    [
      clearCloseTimer,
      clearOpenTimer,
      pointerAway,
      scheduleClose,
      scheduleOpen,
      show,
    ]
  );

  return {
    peek,
    peekOpen: peek === "open",
    containerRef,
    handlers,
    setMenuOpen,
    keptStateChanged,
  };
}

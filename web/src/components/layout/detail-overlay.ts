import { useEffect, useLayoutEffect, useRef, useState } from "react";

/**
 * Behaviour shared by the list-and-details pages (Books, Movies & TV).
 * From `lg` up the details sit in a column beside the list. Below it they
 * cover the page once the person picks an item. The look is in
 * `detail-overlay.module.css`.
 */
const NARROW_SCREEN = "(max-width: 1023.98px)";
const DETAILS_COLUMN = "(min-width: 1024px)";

export function narrowScreen(): boolean {
  return (
    typeof window !== "undefined" &&
    typeof window.matchMedia === "function" &&
    window.matchMedia(NARROW_SCREEN).matches
  );
}

/** True when the details have their own column, so they are always in view. */
export function useDetailsColumn(): boolean {
  const [matches, setMatches] = useState(false);
  useLayoutEffect(() => {
    if (typeof window.matchMedia !== "function") {
      return;
    }
    const query = window.matchMedia(DETAILS_COLUMN);
    const sync = () => setMatches(query.matches);
    sync();
    query.addEventListener("change", sync);
    return () => query.removeEventListener("change", sync);
  }, []);
  return matches;
}

function lockPageScroll(): () => void {
  const root = document.documentElement;
  const body = document.body;
  const scrollY = window.scrollY;
  const previous = {
    rootOverflow: root.style.overflow,
    bodyOverflow: body.style.overflow,
    bodyPosition: body.style.position,
    bodyTop: body.style.top,
    bodyLeft: body.style.left,
    bodyRight: body.style.right,
    bodyWidth: body.style.width,
  };
  root.style.overflow = "hidden";
  body.style.overflow = "hidden";
  body.style.position = "fixed";
  body.style.top = `-${scrollY}px`;
  body.style.left = "0";
  body.style.right = "0";
  body.style.width = "100%";
  return () => {
    root.style.overflow = previous.rootOverflow;
    body.style.overflow = previous.bodyOverflow;
    body.style.position = previous.bodyPosition;
    body.style.top = previous.bodyTop;
    body.style.left = previous.bodyLeft;
    body.style.right = previous.bodyRight;
    body.style.width = previous.bodyWidth;
    window.scrollTo(0, scrollY);
  };
}

/**
 * While the overlay is open on a small screen, the page behind it stays
 * still and focus is on the Close button (`closeRef`). Closing puts focus
 * back on whatever `rememberOpener` saw when the item was picked.
 */
export function useDetailOverlay(open: boolean) {
  const openerRef = useRef<HTMLElement | null>(null);
  const closeRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    if (!open || typeof window.matchMedia !== "function") {
      return;
    }
    const query = window.matchMedia(NARROW_SCREEN);
    let locked = false;
    let opener: HTMLElement | null = null;
    let unlock = () => {};
    const release = () => {
      if (!locked) {
        return;
      }
      locked = false;
      unlock();
      opener?.focus();
      openerRef.current = null;
    };
    const sync = () => {
      if (query.matches && !locked) {
        locked = true;
        opener = openerRef.current;
        closeRef.current?.focus();
        unlock = lockPageScroll();
        return;
      }
      if (!query.matches) {
        release();
      }
    };
    sync();
    query.addEventListener("change", sync);
    return () => {
      query.removeEventListener("change", sync);
      release();
    };
  }, [open]);

  function rememberOpener() {
    openerRef.current =
      document.activeElement instanceof HTMLElement
        ? document.activeElement
        : null;
  }

  return { closeRef, rememberOpener };
}

/**
 * Keeps the selected item of a sideways-scrolling row of chips in view.
 * `selected` is whatever changes when the selection does. With
 * `onlyWhenCut`, a chip that is already whole in the row leaves it alone.
 */
export function useSelectedChipInView<T extends HTMLElement>(
  selected: unknown,
  { onlyWhenCut = false }: { onlyWhenCut?: boolean } = {}
) {
  const ref = useRef<T>(null);
  useLayoutEffect(() => {
    const chip = ref.current?.querySelector<HTMLElement>(
      '[aria-current="page"], [aria-selected="true"]'
    );
    const row = chip?.closest<HTMLElement>("[data-chip-row]");
    if (!chip || !row || row.scrollWidth <= row.clientWidth) {
      return;
    }
    const chipBox = chip.getBoundingClientRect();
    const rowBox = row.getBoundingClientRect();
    if (
      onlyWhenCut &&
      chipBox.left >= rowBox.left &&
      chipBox.right <= rowBox.right
    ) {
      return;
    }
    // Centred, but a chip wider than the row shows its start.
    const inset = Math.max(24, (rowBox.width - chipBox.width) / 2);
    row.scrollLeft += chipBox.left - rowBox.left - inset;
  }, [onlyWhenCut, selected]);
  return ref;
}

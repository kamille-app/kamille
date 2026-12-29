import { type RefObject, useLayoutEffect, useRef, useState } from "react";

/**
 * Radix gives focus back to a dialog's trigger when it closes. Most dialogs
 * here open from state and have no trigger, so focus fell to the top of the
 * page. These remember what had focus when the dialog opened and return to it.
 */
export function useFocusReturn(
  onCloseAutoFocus: ((event: Event) => void) | undefined
) {
  const opener = useRef<HTMLElement | null>(null);
  return {
    opener,
    onCloseAutoFocus: (event: Event) => {
      onCloseAutoFocus?.(event);
      if (event.defaultPrevented) {
        return;
      }
      if (!opener.current) {
        return;
      }
      // What the dialog did may have removed the button that opened it: then
      // stay in the page rather than start again at the top.
      const target = opener.current.isConnected
        ? opener.current
        : document.querySelector<HTMLElement>("[data-app-content]");
      if (target) {
        event.preventDefault();
        target.focus({ preventScroll: !opener.current.isConnected });
      }
    },
  };
}

/** Rendered inside the dialog, so it first renders just before focus moves in. */
export function FocusOpener({
  opener,
}: {
  opener: RefObject<HTMLElement | null>;
}) {
  const [found] = useState(focusedControl);
  useLayoutEffect(() => {
    opener.current = found;
  }, [found, opener]);
  return null;
}

function focusedControl(): HTMLElement | null {
  if (typeof document === "undefined") {
    return null;
  }
  const active = document.activeElement;
  if (!(active instanceof HTMLElement) || active === document.body) {
    return null;
  }
  // Opened from a menu item: the menu is about to go, its button stays.
  const menu = active.closest('[role="menu"]');
  const button = menu?.getAttribute("aria-labelledby");
  return button ? document.getElementById(button) : active;
}

import { useCallback, useEffect, useState } from "react";

export const SECTION_NAV_COLLAPSED_KEY = "section-nav-collapsed";

function readStored(): boolean {
  try {
    return window.localStorage.getItem(SECTION_NAV_COLLAPSED_KEY) === "1";
  } catch {
    return false;
  }
}

function writeStored(collapsed: boolean) {
  try {
    if (collapsed) {
      window.localStorage.setItem(SECTION_NAV_COLLAPSED_KEY, "1");
    } else {
      window.localStorage.removeItem(SECTION_NAV_COLLAPSED_KEY);
    }
  } catch {
    // Private mode or storage off: the choice lasts for this visit only.
  }
}

/**
 * Whether the desktop side menu of a section is
 * collapsed to icons. Starts open on the server and reads the saved
 * choice after mount, so the first render matches the server's.
 */
export function useSectionNavCollapsed() {
  const [collapsed, setCollapsed] = useState(false);

  useEffect(() => {
    setCollapsed(readStored());
  }, []);

  const setAndStore = useCallback((next: boolean) => {
    setCollapsed(next);
    writeStored(next);
  }, []);

  return { collapsed, setCollapsed: setAndStore };
}

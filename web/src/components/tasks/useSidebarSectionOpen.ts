import { useCallback, useEffect, useState } from "react";

/** Sidebar sections of the Tasks page that fold away. */
export type SidebarSection = "labels" | "filters";

export function sidebarSectionKey(section: SidebarSection) {
  return `tasks-sidebar-${section}-open`;
}

function readStored(section: SidebarSection): boolean {
  try {
    return window.localStorage.getItem(sidebarSectionKey(section)) === "1";
  } catch {
    return false;
  }
}

function writeStored(section: SidebarSection, open: boolean) {
  try {
    if (open) {
      window.localStorage.setItem(sidebarSectionKey(section), "1");
    } else {
      window.localStorage.removeItem(sidebarSectionKey(section));
    }
  } catch {
    // Private mode or storage off: the choice lasts for this visit only.
  }
}

/**
 * Whether a Tasks sidebar section (Labels, Filters) is open. Sections
 * start collapsed. The choice is kept in this browser, and is read after
 * mount so the first render matches the server's.
 */
export function useSidebarSectionOpen(section: SidebarSection) {
  const [open, setOpen] = useState(false);

  useEffect(() => {
    setOpen(readStored(section));
  }, [section]);

  const toggle = useCallback(() => {
    setOpen((current) => {
      const next = !current;
      writeStored(section, next);
      return next;
    });
  }, [section]);

  return { open, toggle };
}

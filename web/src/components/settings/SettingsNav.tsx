import { useProvider } from "@/lib/integrations/availability";
import { useCallback } from "react";
import { SectionNav } from "@/components/section-nav/SectionNav";
import { useHasPassword } from "@/lib/auth/use-has-password";
import {
  SETTINGS_GROUPS,
  searchSettings,
  settingsPageForPath,
} from "./settings-index";

type SettingsNavProps = {
  currentPath: string;
  /** "sidebar" for the desktop side menu, "menu" for the phone screen. */
  variant: "sidebar" | "menu";
  /** Sidebar only: show just the page icons. */
  collapsed?: boolean;
  /** Sidebar only: when given, the menu can be collapsed to icons. */
  onCollapsedChange?: (collapsed: boolean) => void;
};

export function SettingsNav({
  currentPath,
  variant,
  collapsed,
  onCollapsedChange,
}: SettingsNavProps) {
  const hasPassword = useHasPassword();
  const hevy = useProvider("hevy");
  const spotify = useProvider("spotify");
  const search = useCallback(
    (query: string) =>
      searchSettings(query, { hasPassword }).filter(
        ({ entry }) =>
          (hevy || entry.anchor !== "hevy-send-workouts") &&
          (spotify || entry.anchor !== "music-sharing")
      ),
    [hasPassword, hevy, spotify]
  );
  return (
    <SectionNav
      collapsed={collapsed}
      copy={{
        navLabel: "Settings",
        searchLabel: "Search settings",
        placeholder: "Search settings",
        empty: (query) => `No settings match “${query}”.`,
      }}
      currentPath={currentPath}
      onCollapsedChange={onCollapsedChange}
      groups={SETTINGS_GROUPS}
      pageForPath={settingsPageForPath}
      search={search}
      variant={variant}
    />
  );
}

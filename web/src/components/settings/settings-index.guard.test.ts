import { describe, expect, it } from "vitest";
import { COMMANDS } from "@/components/command-menu/commands";
import {
  SETTINGS_GROUPS,
  SETTINGS_PAGES,
  searchSettings,
  settingsPageForPath,
} from "./settings-index";

/** An account that every setting is there for. */
const ANY = { hasPassword: true };

describe("settings index", () => {
  it("lists every Settings route the command menu links to", () => {
    const settingsRoutes = COMMANDS.flatMap((command) =>
      command.run.kind === "navigate" &&
      command.run.to.startsWith("/dashboard/settings/")
        ? [command.run.to]
        : []
    );
    const pageRoutes = SETTINGS_PAGES.map((page) => page.to);
    for (const route of settingsRoutes) {
      expect(pageRoutes).toContain(route);
    }
  });

  it("gives every page a unique id and every entry a unique anchor", () => {
    expect(new Set(SETTINGS_PAGES.map((page) => page.id)).size).toBe(
      SETTINGS_PAGES.length
    );
    const anchors = SETTINGS_PAGES.filter((page) => !page.external).flatMap(
      (page) => page.entries.map((entry) => entry.anchor)
    );
    expect(anchors.every(Boolean)).toBe(true);
    expect(new Set(anchors).size).toBe(anchors.length);
  });

  it("groups pages as You, Training and Connections", () => {
    expect(SETTINGS_GROUPS.map((group) => group.label)).toEqual([
      "You",
      "Training",
      "Connections",
    ]);
  });

  it("finds the page for a path and its children", () => {
    expect(settingsPageForPath("/dashboard/settings/fitness")?.id).toBe(
      "fitness"
    );
    expect(settingsPageForPath("/dashboard/integrations/hevy")?.id).toBe(
      "integrations"
    );
    expect(settingsPageForPath("/dashboard/settings")).toBeUndefined();
  });
});

describe("searchSettings", () => {
  it("returns nothing for an empty query", () => {
    expect(searchSettings("   ", ANY)).toEqual([]);
  });

  it("offers the password settings only to an account with a password", () => {
    const anchors = (hasPassword: boolean) =>
      searchSettings("security", { hasPassword }).map((r) => r.entry.anchor);
    expect(anchors(true)).toEqual(["change-password", "sign-out-elsewhere"]);
    expect(anchors(false)).toEqual(["sign-out-elsewhere"]);
  });

  it("matches labels, descriptions and keywords without case", () => {
    expect(searchSettings("PASSWORD", ANY).map((r) => r.entry.label)).toContain(
      "Change password"
    );
    expect(searchSettings("lbs", ANY).map((r) => r.entry.label)).toEqual([
      "Weight unit",
    ]);
    expect(searchSettings("strava", ANY).map((r) => r.page.id)).toContain(
      "integrations"
    );
  });

  it("needs every word to match", () => {
    const labels = searchSettings("email summary", ANY).map(
      (r) => r.entry.label
    );
    expect(labels).toEqual(["Summary email"]);
  });

  it("finds Friends from add friend, find people and search", () => {
    for (const query of ["add friend", "find people", "search"]) {
      expect(
        searchSettings(query, ANY).some(
          (result) => result.entry.anchor === "friends"
        )
      ).toBe(true);
    }
  });

  it("finds Music and Movies & TV sharing on the Social page", () => {
    for (const query of ["spotify", "playlist", "songs", "feed sharing"]) {
      expect(
        searchSettings(query, ANY).some(
          (result) =>
            result.page.id === "social" &&
            result.entry.anchor === "music-sharing"
        )
      ).toBe(true);
    }
    for (const query of ["movies", "tv sharing"]) {
      expect(
        searchSettings(query, ANY).some(
          (result) =>
            result.page.id === "social" &&
            result.entry.anchor === "watch-sharing"
        )
      ).toBe(true);
    }
  });

  it("puts label matches before description matches", () => {
    const labels = searchSettings("unit", ANY).map((r) => r.entry.label);
    expect(labels.slice(0, 4)).toEqual([
      "Temperature unit",
      "Weight unit",
      "Distance unit",
      "Elevation unit",
    ]);
  });
});

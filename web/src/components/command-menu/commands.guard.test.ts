import { describe, expect, it } from "vitest";
import { COMMANDS, commandsForTab, groupByCategory, nextTab } from "./commands";
import { isCommandMenuShortcut } from "./open-command-menu";

const key = (
  overrides: Partial<{
    key: string;
    metaKey: boolean;
    ctrlKey: boolean;
    altKey: boolean;
    shiftKey: boolean;
  }>
) => ({
  key: "k",
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  ...overrides,
});

describe("command menu commands", () => {
  it("gives every command a unique id and label", () => {
    expect(new Set(COMMANDS.map((c) => c.id)).size).toBe(COMMANDS.length);
    expect(new Set(COMMANDS.map((c) => c.label)).size).toBe(COMMANDS.length);
  });

  it("filters by tab and keeps everything on All", () => {
    expect(commandsForTab(COMMANDS, "all")).toHaveLength(COMMANDS.length);
    const pages = commandsForTab(COMMANDS, "pages");
    expect(pages.length).toBeGreaterThan(0);
    expect(pages.every((c) => c.category === "pages")).toBe(true);
  });

  it("groups in a fixed order and drops empty groups", () => {
    expect(groupByCategory(COMMANDS).map((g) => g.category)).toEqual([
      "actions",
      "pages",
      "settings",
    ]);
    expect(
      groupByCategory(commandsForTab(COMMANDS, "settings")).map(
        (g) => g.category
      )
    ).toEqual(["settings"]);
  });

  it("cycles tabs in both directions", () => {
    expect(nextTab("all", 1)).toBe("actions");
    expect(nextTab("settings", 1)).toBe("tasks");
    expect(nextTab("tasks", 1)).toBe("all");
    expect(nextTab("all", -1)).toBe("tasks");
  });

  it("opens on Ctrl+K or Cmd+K only", () => {
    expect(isCommandMenuShortcut(key({ ctrlKey: true }))).toBe(true);
    expect(isCommandMenuShortcut(key({ metaKey: true, key: "K" }))).toBe(true);
    expect(isCommandMenuShortcut(key({}))).toBe(false);
    expect(isCommandMenuShortcut(key({ ctrlKey: true, shiftKey: true }))).toBe(
      false
    );
    expect(isCommandMenuShortcut(key({ ctrlKey: true, key: "j" }))).toBe(false);
  });

  it("lists Books immediately after Music", () => {
    const pages = COMMANDS.filter((command) => command.category === "pages");
    const music = pages.findIndex((command) => command.label === "Music");
    expect(pages[music + 1]?.label).toBe("Books");
    expect(pages[music + 1]?.run).toEqual({
      kind: "navigate",
      to: "/dashboard/books",
    });
    expect(pages[music + 2]?.label).toBe("Movies & TV");
    expect(pages[music + 2]?.run).toEqual({
      kind: "navigate",
      to: "/dashboard/movies",
    });
  });

  it("sends Log food to the Food tab of Health with the add flag", () => {
    const logFood = COMMANDS.find((c) => c.id === "action:log-food");
    expect(logFood?.run).toEqual({
      kind: "navigate",
      to: "/dashboard/health",
      search: { tab: "food", add: true },
    });
  });

  it("has one Health page and no separate Nutrition page", () => {
    const pages = COMMANDS.filter((command) => command.category === "pages");
    expect(pages.map((command) => command.label)).not.toContain("Nutrition");
    expect(
      COMMANDS.some((command) =>
        command.run.kind === "navigate"
          ? command.run.to.startsWith("/dashboard/nutrition")
          : false
      )
    ).toBe(false);
    const health = pages.find((command) => command.label === "Health");
    expect(health?.run).toEqual({ kind: "navigate", to: "/dashboard/health" });
    for (const word of [
      "nutrition",
      "food",
      "macros",
      "weight",
      "whoop",
      "calories",
    ]) {
      expect(health?.keywords, word).toContain(word);
    }
  });
});

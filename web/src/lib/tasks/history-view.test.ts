import { describe, expect, it } from "vitest";
import {
  groupHistoryByDay,
  historyDayTitle,
  historyWindow,
} from "@/lib/tasks/view";

describe("historyDayTitle", () => {
  it("writes days the way Todoist's report does", () => {
    expect(historyDayTitle("2026-12-16", "2026-12-16")).toBe(
      "Dec 16 · Today · Wednesday"
    );
    expect(historyDayTitle("2026-12-15", "2026-12-16")).toBe(
      "Dec 15 · Yesterday · Tuesday"
    );
    expect(historyDayTitle("2026-12-13", "2026-12-16")).toBe("Dec 13 · Sunday");
    expect(historyDayTitle("2025-12-31", "2026-01-02")).toBe(
      "Dec 31, 2025 · Wednesday"
    );
  });
});

describe("historyWindow", () => {
  it("starts each range at local midnight", () => {
    const midnight = (y: number, m: number, d: number) =>
      new Date(y, m - 1, d).toISOString();
    expect(historyWindow("any", "2026-12-16")).toEqual({});
    expect(historyWindow("today", "2026-12-16")).toEqual({
      since: midnight(2026, 12, 16),
    });
    expect(historyWindow("yesterday", "2026-12-16")).toEqual({
      since: midnight(2026, 12, 15),
      until: midnight(2026, 12, 16),
    });
    expect(historyWindow("week", "2026-12-16")).toEqual({
      since: midnight(2026, 12, 10),
    });
    expect(historyWindow("month", "2026-12-16")).toEqual({
      since: midnight(2026, 11, 17),
    });
  });
});

describe("groupHistoryByDay", () => {
  it("keeps the order and splits at local days", () => {
    const at = (d: number, h: number) => new Date(2026, 11, d, h).toISOString();
    const groups = groupHistoryByDay([
      { at: at(16, 9) },
      { at: at(15, 22) },
      { at: at(15, 1) },
    ]);
    expect(groups.map((group) => [group.day, group.entries.length])).toEqual([
      ["2026-12-16", 1],
      ["2026-12-15", 2],
    ]);
  });
});

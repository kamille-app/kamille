import { describe, expect, it } from "vitest";
import type { LogEntry } from "@/components/nutrition/types";
import {
  dayTimeline,
  hourLabel,
  hourRange,
  hoursBetween,
  shortHour,
} from "./timeline";

function entry(id: string, loggedHour: number): LogEntry {
  return {
    id,
    localDate: "2026-12-12",
    loggedHour,
    loggedMinute: 0,
    entryKind: "quick_add",
    foodName: id,
  } as LogEntry;
}

const window = { startHour: 6, endHour: 22 };

function shape(entries: LogEntry[]) {
  const { rows, earlier, later } = dayTimeline(entries, window);
  const range = (gap: { start: number; end: number } | null) =>
    gap && `${gap.start}-${gap.end}`;
  return [
    range(earlier),
    rows.map((row) =>
      row.kind === "hour"
        ? `h${row.hour}:${row.entries.length}`
        : `gap${range(row)}`
    ),
    range(later),
  ];
}

describe("dayTimeline", () => {
  it("folds an empty day into one gap", () => {
    expect(shape([])).toEqual([null, ["gap6-22"], null]);
  });

  it("starts at the first food and ends at the last", () => {
    expect(
      shape([entry("yogurt", 8), entry("banana", 10), entry("bowl", 13)])
    ).toEqual([
      "6-7",
      ["h8:1", "gap9-9", "h10:1", "gap11-12", "h13:1"],
      "14-22",
    ]);
  });

  it("groups several foods logged in the same hour", () => {
    expect(shape([entry("a", 12), entry("b", 12)])).toEqual([
      "6-11",
      ["h12:2"],
      "13-22",
    ]);
  });

  it("has no empty hours around food logged outside the window", () => {
    expect(shape([entry("late snack", 23), entry("early", 2)])).toEqual([
      null,
      ["h2:1", "gap3-22", "h23:1"],
      null,
    ]);
  });
});

describe("hour helpers", () => {
  it("labels hours on a 12-hour clock", () => {
    expect(hourLabel(0)).toBe("12:00 AM");
    expect(hourLabel(9)).toBe("9:00 AM");
    expect(hourLabel(12)).toBe("12:00 PM");
    expect(hourLabel(21)).toBe("9:00 PM");
  });

  it("lists the hours in a gap", () => {
    expect(hoursBetween(14, 16)).toEqual([14, 15, 16]);
  });

  it("names hours the short way", () => {
    expect([0, 8, 12, 13].map(shortHour)).toEqual([
      "midnight",
      "8 AM",
      "noon",
      "1 PM",
    ]);
    expect(hourRange(9, 9)).toBe("9 AM");
    expect(hourRange(6, 7)).toBe("6 to 7 AM");
    expect(hourRange(10, 12)).toBe("10 AM to noon");
    expect(hourRange(9, 22)).toBe("9 AM to 10 PM");
    expect(hourRange(0, 5)).toBe("midnight to 5 AM");
  });
});

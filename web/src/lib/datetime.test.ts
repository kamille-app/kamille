import { describe, expect, it } from "vitest";
import {
  formatAnalyticsBucketLabel,
  formatAppCalendarDate,
  formatAppChartDay,
  formatAppDate,
  formatAppDateTime,
  formatRelativeTime,
  localCalendarDay,
  relativeTimeRefreshDelay,
} from "./datetime";

describe("localCalendarDay", () => {
  // 10:34 PM Monday Dec 14 in New York is 03:34 on Dec 15 in UTC.
  const lateEvening = new Date("2026-12-15T03:34:00.000Z");
  // 12:30 AM Tuesday Dec 15 in New York.
  const afterMidnight = new Date("2026-12-15T05:30:00.000Z");

  it("keeps the evening on the person's own day, not the UTC one", () => {
    expect(localCalendarDay(lateEvening, "America/New_York")).toBe(
      "2026-12-14"
    );
    expect(localCalendarDay(lateEvening, "UTC")).toBe("2026-12-15");
  });

  it("moves to the next day after local midnight", () => {
    expect(localCalendarDay(afterMidnight, "America/New_York")).toBe(
      "2026-12-15"
    );
  });

  it("reads days east of UTC too", () => {
    // 07:00 on Dec 15 in Tokyo is still Dec 14 in UTC.
    expect(
      localCalendarDay(new Date("2026-12-14T22:00:00.000Z"), "Asia/Tokyo")
    ).toBe("2026-12-15");
  });

  it("uses the runtime's own zone when none is given", () => {
    const runtimeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;
    for (const at of [lateEvening, afterMidnight]) {
      expect(localCalendarDay(at)).toBe(localCalendarDay(at, runtimeZone));
    }
  });

  it("rejects an unknown zone", () => {
    expect(() => localCalendarDay(lateEvening, "Not/AZone")).toThrow(
      RangeError
    );
  });
});

describe("app date formats", () => {
  it("formats a local calendar day", () => {
    expect(formatAppDate(new Date(2026, 9, 6, 15, 4))).toBe("Oct 6, 2026");
  });

  it("keeps the written calendar day for an ISO timestamp", () => {
    expect(formatAppCalendarDate("2026-10-06T00:30:00.000Z")).toBe(
      "Oct 6, 2026"
    );
  });

  it("labels an analytics bucket by the day written in it", () => {
    expect(formatAppChartDay("2026-10-06 00:00:00")).toBe("Oct 6");
    expect(formatAppChartDay("2026-10-07 00:00:00+00")).toBe("Oct 7");
  });

  it("adds the year when an analytics series crosses a year", () => {
    const months = ["2024-06-01 00:00:00", "2025-06-01 00:00:00"];
    expect(formatAnalyticsBucketLabel(months[0], months)).toBe("Jun 2024");
    expect(
      formatAnalyticsBucketLabel("2026-10-06 00:00:00", [
        "2026-10-05 00:00:00",
        "2026-10-06 00:00:00",
      ])
    ).toBe("Oct 6");
    expect(
      formatAnalyticsBucketLabel("2024-06-15 00:00:00", [
        "2024-06-15 00:00:00",
        "2025-06-15 00:00:00",
      ])
    ).toBe("Jun 15, 2024");
  });

  it("formats a local date and time", () => {
    expect(formatAppDateTime(new Date(2026, 9, 6, 17, 34))).toBe(
      "Oct 6, 2026 at 5:34 PM"
    );
  });
});

describe("relative time", () => {
  const target = new Date("2026-10-06T12:00:00.000Z");

  it("starts at 0 seconds and advances", () => {
    expect(formatRelativeTime(target, target)).toBe("0 seconds ago");
    expect(formatRelativeTime(target, new Date(target.getTime() + 1000))).toBe(
      "1 second ago"
    );
    expect(
      formatRelativeTime(target, new Date(target.getTime() + 60_000))
    ).toBe("1 minute ago");
  });

  it("refreshes every second in the first minute, then on the next minute", () => {
    expect(relativeTimeRefreshDelay(target.getTime(), target.getTime())).toBe(
      1000
    );
    expect(
      relativeTimeRefreshDelay(target.getTime(), target.getTime() + 61_000)
    ).toBe(59_000);
  });
});

import { describe, expect, it } from "vitest";
import { realCalendarDate } from "@/lib/dates/calendar-date";
import { parseWeekField } from "@/lib/training-week/input";

describe("realCalendarDate", () => {
  it("keeps a day that exists, as the week's own check does", () => {
    for (const day of ["2026-12-21", "2028-02-29", "0099-01-01"]) {
      let week: string | null;
      try {
        week = parseWeekField(day);
      } catch {
        week = null;
      }
      expect(realCalendarDate(day)).toBe(week);
    }
    expect(realCalendarDate("2028-02-29")).toBe("2028-02-29");
  });

  it("refuses anything else", () => {
    for (const value of ["", "2026-02-30", "2026-13-01", "2026-1-1", "x"]) {
      expect(realCalendarDate(value)).toBeNull();
    }
  });
});

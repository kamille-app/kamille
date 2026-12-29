import { describe, expect, it } from "vitest";
import {
  nextWeekDate,
  parseTypedDate,
  quickDates,
  shortDay,
  weekendDate,
} from "@/lib/tasks/reschedule";

// 2026-12-15 is a Tuesday.
const TUESDAY = "2026-12-15";

describe("quickDates", () => {
  it("matches Todoist's picker on a weekday", () => {
    expect(quickDates(TUESDAY)).toEqual([
      { key: "today", label: "Today", date: "2026-12-15" },
      { key: "tomorrow", label: "Tomorrow", date: "2026-12-16" },
      { key: "weekend", label: "This weekend", date: "2026-12-19" },
      { key: "nextWeek", label: "Next week", date: "2026-12-21" },
    ]);
  });

  it("moves the weekend on once it has started", () => {
    expect(weekendDate("2026-12-19")).toBe("2026-12-26");
    expect(weekendDate("2026-12-20")).toBe("2026-12-26");
    expect(quickDates("2026-12-19")[2]?.label).toBe("Next weekend");
  });

  it("takes next week from a Monday to the following Monday", () => {
    expect(nextWeekDate("2026-12-21")).toBe("2026-12-28");
    expect(nextWeekDate("2026-12-20")).toBe("2026-12-21");
  });
});

describe("shortDay", () => {
  it("shows the weekday within a week, else the date", () => {
    expect(shortDay("2026-12-16", TUESDAY)).toBe("Wed");
    expect(shortDay("2026-12-21", TUESDAY)).toBe("Mon, Dec 21");
    expect(shortDay("2027-01-05", TUESDAY)).toBe("Tue, Jan 5, 2027");
  });
});

describe("parseTypedDate", () => {
  it.each([
    ["today", "2026-12-15"],
    ["Tom", "2026-12-16"],
    ["tomorrow", "2026-12-16"],
    ["fri", "2026-12-18"],
    ["Friday", "2026-12-18"],
    ["tue", "2026-12-15"],
    ["next fri", "2026-12-25"],
    ["next week", "2026-12-21"],
    ["weekend", "2026-12-19"],
    ["in 3 days", "2026-12-18"],
    ["2 weeks", "2026-12-29"],
    ["in 1 month", "2027-01-15"],
    ["dec 20", "2026-12-20"],
    ["20 Dec", "2026-12-20"],
    ["jan 3", "2027-01-03"],
    ["December 31st 2027", "2027-12-31"],
    ["12/24", "2026-12-24"],
    ["1/2/27", "2027-01-02"],
    ["2027-02-01", "2027-02-01"],
  ])("reads %s", (text, date) => {
    expect(parseTypedDate(text, TUESDAY)).toBe(date);
  });

  it.each(["", "soon", "dec 10 2026", "2026-12-01", "2/30", "13/1", "fri 9am"])(
    "rejects %s",
    (text) => {
      expect(parseTypedDate(text, TUESDAY)).toBeNull();
    }
  );

  it("keeps a month-end date inside a shorter month", () => {
    expect(parseTypedDate("in 1 month", "2027-01-31")).toBe("2027-02-28");
  });
});

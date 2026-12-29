import { describe, expect, it } from "vitest";
import { parsePastDate, parseTypedDate } from "@/lib/dates/typed-date";

// 2026-12-15 is a Tuesday.
const TUESDAY = "2026-12-15";

describe("parsePastDate", () => {
  it.each([
    ["today", "2026-12-15"],
    ["Yesterday", "2026-12-14"],
    ["yday", "2026-12-14"],
    ["tue", "2026-12-15"],
    ["fri", "2026-12-11"],
    ["Friday", "2026-12-11"],
    ["last friday", "2026-12-11"],
    ["last Tuesday", "2026-12-08"],
    ["last mon", "2026-12-14"],
    ["3 days ago", "2026-12-12"],
    ["2 weeks ago", "2026-12-01"],
    ["a week ago", "2026-12-08"],
    ["last week", "2026-12-08"],
    ["last month", "2026-11-15"],
    ["1 month ago", "2026-11-15"],
    ["2 years ago", "2024-12-15"],
    ["dec 3", "2026-12-03"],
    ["3 Dec", "2026-12-03"],
    ["December 3rd", "2026-12-03"],
    ["dec 15", "2026-12-15"],
    // A day still to come this year is last year's.
    ["dec 20", "2025-12-20"],
    ["jan 3", "2026-01-03"],
    ["12/3", "2026-12-03"],
    ["12/20", "2025-12-20"],
    ["12/3/2025", "2025-12-03"],
    ["12/3/25", "2025-12-03"],
    ["Dec 3, 2019", "2019-12-03"],
    ["3 december 1998", "1998-12-03"],
    ["2025-12-03", "2025-12-03"],
    // February 29 goes back to the last leap year.
    ["feb 29", "2024-02-29"],
  ])("reads %s", (text, date) => {
    expect(parsePastDate(text, TUESDAY)).toBe(date);
  });

  it.each(["", "soon", "next week", "2/30", "13/1", "fri 9am", "in 3 days"])(
    "rejects %s",
    (text) => {
      expect(parsePastDate(text, TUESDAY)).toBeNull();
    }
  );

  it("still reads a date that is ahead when it says so", () => {
    expect(parsePastDate("tomorrow", TUESDAY)).toBe("2026-12-16");
    expect(parsePastDate("1/2/2027", TUESDAY)).toBe("2027-01-02");
  });

  it("keeps a month-end date inside a shorter month", () => {
    expect(parsePastDate("last month", "2027-03-31")).toBe("2027-02-28");
  });
});

describe("parseTypedDate still looks forward", () => {
  it.each([
    ["fri", "2026-12-18"],
    ["dec 20", "2026-12-20"],
    ["12/3", "2027-12-03"],
    ["on dec 20", "2026-12-20"],
  ])("reads %s", (text, date) => {
    expect(parseTypedDate(text, TUESDAY)).toBe(date);
  });

  it("keeps past days out unless allowed", () => {
    expect(parseTypedDate("2026-12-01", TUESDAY)).toBeNull();
    expect(parseTypedDate("2026-12-01", TUESDAY, { allowPast: true })).toBe(
      "2026-12-01"
    );
  });
});

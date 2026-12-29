import { describe, expect, it } from "vitest";
import { dayInWords, formatClock, parseClock } from "./clock";

describe("parseClock", () => {
  it.each([
    ["8pm", "20:00"],
    ["8 PM", "20:00"],
    ["8 p.m.", "20:00"],
    ["20:00", "20:00"],
    ["9:30 am", "09:30"],
    ["9:30am", "09:30"],
    ["0930", "09:30"],
    ["12am", "00:00"],
    ["12pm", "12:00"],
    ["noon", "12:00"],
    ["midnight", "00:00"],
    ["7", "07:00"],
  ])("reads %j as %s", (text, time) => {
    expect(parseClock(text)).toBe(time);
  });

  it.each(["", "25:00", "13pm", "8:75", "tea time", "0am"])(
    "can't read %j",
    (text) => {
      expect(parseClock(text)).toBeNull();
    }
  );

  it("formats a time back to words", () => {
    expect(formatClock("20:00")).toBe("8 PM");
    expect(formatClock("09:30")).toBe("9:30 AM");
    expect(formatClock("00:00")).toBe("12 AM");
  });
});

describe("dayInWords", () => {
  const today = "2026-12-15";
  it("names near days and spells out the rest", () => {
    expect(dayInWords(today, today)).toBe("Today");
    expect(dayInWords("2026-12-16", today)).toBe("Tomorrow");
    expect(dayInWords("2026-12-14", today)).toBe("Yesterday");
    expect(dayInWords("2026-12-18", today)).toBe("Fri, Dec 18");
    expect(dayInWords("2027-01-08", today)).toBe("Fri, Jan 8, 2027");
  });
});

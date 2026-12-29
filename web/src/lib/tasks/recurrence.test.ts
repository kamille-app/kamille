import { describe, expect, it } from "vitest";
import {
  firstOccurrence,
  looksRecurring,
  nextOccurrence,
  parseRepeat,
  type RepeatRule,
  repeatState,
} from "./recurrence";

function rule(text: string): RepeatRule {
  const parsed = parseRepeat(text);
  if (!parsed.recurring || !parsed.rule) {
    throw new Error(`expected a rule for "${text}"`);
  }
  return parsed.rule;
}

/** Completes an occurrence due on `date` (and `time`) on `today`. */
function next(
  text: string,
  date: string,
  today: string,
  options: { time?: string; now?: string; firstDate?: string } = {}
) {
  const parsed = rule(text);
  return nextOccurrence({
    rule: parsed,
    state: repeatState(parsed, options.firstDate ?? date),
    due: { date, time: options.time ?? null },
    today,
    now: options.now,
  });
}

describe("parseRepeat", () => {
  it("leaves one-off due strings alone", () => {
    expect(parseRepeat("tomorrow")).toEqual({ recurring: false });
    expect(parseRepeat("2026-12-20")).toEqual({ recurring: false });
    expect(looksRecurring("Every Monday")).toBe(true);
    expect(looksRecurring("next monday")).toBe(false);
  });

  it("reads plain intervals and shorthands", () => {
    expect(rule("every day")).toMatchObject({ unit: "day", interval: 1 });
    expect(rule("everyday")).toMatchObject({ unit: "day", interval: 1 });
    expect(rule("Daily")).toMatchObject({ unit: "day", interval: 1 });
    expect(rule("every 3 months")).toMatchObject({
      unit: "month",
      interval: 3,
    });
    expect(rule("every quarter")).toMatchObject({
      unit: "month",
      interval: 3,
    });
    expect(rule("every other week")).toMatchObject({
      unit: "week",
      interval: 2,
    });
    expect(rule("every 3 workday")).toMatchObject({
      unit: "workday",
      interval: 3,
    });
  });

  it("reads every! and after as counting from completion", () => {
    expect(rule("every! 3 days")).toMatchObject({
      fromCompletion: true,
      unit: "day",
      interval: 3,
    });
    expect(rule("after 10 days")).toMatchObject({
      fromCompletion: true,
      interval: 10,
    });
    expect(rule("every 3 days").fromCompletion).toBe(false);
  });

  it("reads specific days, times and limits", () => {
    expect(rule("ev mon, fri at 20:00")).toMatchObject({
      unit: "week",
      time: "20:00",
      selectors: [
        { kind: "weekday", weekday: 1 },
        { kind: "weekday", weekday: 5 },
      ],
    });
    expect(rule("every last workday at 3pm")).toMatchObject({
      unit: "month",
      time: "15:00",
      selectors: [{ kind: "monthWorkday", n: -1 }],
    });
    expect(rule("every 2nd monday").selectors).toEqual([
      { kind: "monthNthWeekday", n: 2, weekday: 1 },
    ]);
    expect(rule("every 14 jan, 14 apr").selectors).toEqual([
      { kind: "yearDate", month: 1, day: 14 },
      { kind: "yearDate", month: 4, day: 14 },
    ]);
    expect(rule("every 2 weeks starting 3 January")).toMatchObject({
      unit: "week",
      interval: 2,
      start: { kind: "date", year: null, month: 1, day: 3 },
    });
    expect(rule("every 12 hours starting at 9pm")).toMatchObject({
      unit: "hour",
      interval: 12,
      time: "21:00",
    });
    expect(rule("everyday from 10 May until 20 May").end).toEqual({
      kind: "date",
      spec: { kind: "date", year: null, month: 5, day: 20 },
    });
  });

  it("flags repeat rules it can't read", () => {
    const parsed = parseRepeat("every blue moon");
    expect(parsed).toMatchObject({ recurring: true, rule: null });
    expect(parseRepeat("every mon, 15th")).toMatchObject({ rule: null });
  });
});

describe("nextOccurrence", () => {
  it("moves a daily task done late to tomorrow, as Todoist does", () => {
    expect(next("every day", "2026-12-12", "2026-12-13")).toEqual({
      date: "2026-12-14",
      time: null,
    });
    expect(next("every day", "2026-12-13", "2026-12-13")?.date).toBe(
      "2026-12-14"
    );
  });

  it("keeps the cycle for every and restarts it for every!", () => {
    expect(next("every 3 months", "2027-01-10", "2027-01-13")?.date).toBe(
      "2027-04-10"
    );
    expect(next("every! 3 months", "2027-01-10", "2027-01-20")?.date).toBe(
      "2027-04-20"
    );
    expect(next("every! 2 days", "2026-12-01", "2026-12-13")?.date).toBe(
      "2026-12-15"
    );
  });

  it("skips to the following occurrence when done early", () => {
    expect(next("every monday", "2026-12-14", "2026-12-13")?.date).toBe(
      "2026-12-21"
    );
  });

  it("catches up a task that is weeks overdue", () => {
    expect(next("every monday", "2026-11-23", "2026-12-13")?.date).toBe(
      "2026-12-14"
    );
  });

  it("follows weekday lists, every other, and workdays", () => {
    expect(next("every mon, fri", "2026-12-14", "2026-12-14")?.date).toBe(
      "2026-12-18"
    );
    expect(next("every other fri", "2026-12-18", "2026-12-18")?.date).toBe(
      "2027-01-01"
    );
    expect(next("every weekday", "2026-12-18", "2026-12-18")?.date).toBe(
      "2026-12-21"
    );
    expect(
      next("every 2 weeks on mon, fri", "2026-12-18", "2026-12-18")?.date
    ).toBe("2026-12-28");
  });

  it("keeps the 31st through short months", () => {
    const monthly = rule("every month");
    const state = repeatState(monthly, "2027-01-31");
    const feb = nextOccurrence({
      rule: monthly,
      state,
      due: { date: "2027-01-31", time: null },
      today: "2027-01-31",
    });
    expect(feb?.date).toBe("2027-02-28");
    const march = nextOccurrence({
      rule: monthly,
      state,
      due: { date: "2027-02-28", time: null },
      today: "2027-02-28",
    });
    expect(march?.date).toBe("2027-03-31");
    expect(next("every last day", "2027-01-31", "2027-01-31")?.date).toBe(
      "2027-02-28"
    );
  });

  it("moves nth-weekday rules to the next month", () => {
    expect(next("every 2nd monday", "2026-12-14", "2026-12-14")?.date).toBe(
      "2027-01-11"
    );
  });

  it("handles yearly dates and hours", () => {
    expect(next("every jan 14, jun 15", "2027-01-14", "2027-01-14")?.date).toBe(
      "2027-06-15"
    );
    expect(
      next("every 12 hours", "2026-12-13", "2026-12-13", {
        time: "09:00",
        now: "10:00",
      })
    ).toEqual({ date: "2026-12-13", time: "21:00" });
    expect(
      next("every day at 9am", "2026-12-13", "2026-12-13", { time: "09:00" })
    ).toEqual({ date: "2026-12-14", time: "09:00" });
  });

  it("ends when the rule's last day has passed", () => {
    expect(
      next("every day until dec 20", "2026-12-20", "2026-12-20", {
        firstDate: "2026-12-13",
      })
    ).toBeNull();
    expect(
      next("every day until dec 20", "2026-12-19", "2026-12-19", {
        firstDate: "2026-12-13",
      })?.date
    ).toBe("2026-12-20");
  });
});

describe("firstOccurrence and repeatState", () => {
  it("starts on the first matching day", () => {
    expect(firstOccurrence(rule("every weekday"), "2026-12-13").date).toBe(
      "2026-12-14"
    );
    expect(
      firstOccurrence(rule("every fri starting jan 1"), "2026-12-13").date
    ).toBe("2027-01-01");
    expect(firstOccurrence(rule("every day at 7am"), "2026-12-13")).toEqual({
      date: "2026-12-13",
      time: "07:00",
    });
  });

  it("resolves end dates from the first occurrence", () => {
    expect(repeatState(rule("every day for 3 weeks"), "2026-12-13")).toEqual({
      until: "2027-01-02",
      anchorDay: null,
    });
    expect(repeatState(rule("every day until aug 3"), "2026-12-13").until).toBe(
      "2027-08-03"
    );
    expect(repeatState(rule("every month"), "2027-01-31").anchorDay).toBe(31);
  });
});

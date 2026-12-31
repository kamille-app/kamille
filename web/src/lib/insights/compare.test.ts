import { describe, expect, it } from "vitest";
import {
  INSIGHTS_FIRST_DAY,
  sampleInsights,
} from "@/components/insights/insights-fixture";
import {
  directionSentence,
  monthRow,
  monthRowText,
  monthSentence,
  monthsOf,
  monthWindow,
  openingMonth,
  pairSentence,
  shadeOf,
  shadesFor,
  splitPair,
  weekendSentence,
} from "@/lib/insights/compare";
import { MEASURES, type MeasureKey } from "@/lib/insights/measures";
import {
  daysBetween,
  type InsightsData,
  type PairedDay,
} from "@/lib/insights/series";

/** Values for each day from `from`, in order. */
function record(from: string, to: string, value: (index: number) => number) {
  return Object.fromEntries(
    daysBetween(from, to).map((day, index) => [day, value(index)])
  );
}

function history(
  today: string,
  firstDay: string,
  values: InsightsData["values"]
): InsightsData {
  return { today, firstDay, values, books: [] };
}

describe("months", () => {
  it("compares an unfinished month with the same days of the one before", () => {
    const data = sampleInsights();
    expect(monthWindow(data, "2026-12-01")).toEqual({
      month: "2026-12-01",
      current: { from: "2026-12-01", to: "2026-12-17" },
      previous: { from: "2026-11-01", to: "2026-11-17" },
      partial: true,
    });
    expect(monthWindow(data, "2026-11-01")).toMatchObject({
      current: { from: "2026-11-01", to: "2026-11-30" },
      previous: { from: "2026-10-01", to: "2026-10-31" },
      partial: false,
    });
  });

  it("stops at the end of a shorter month before", () => {
    const data = history("2026-03-31", "2026-01-01", {});
    expect(monthWindow(data, "2026-03-01").previous).toEqual({
      from: "2026-02-01",
      to: "2026-02-28",
    });
  });

  it("opens the month before during the first week", () => {
    const at = (today: string) =>
      openingMonth(history(today, "2026-06-22", {}));
    expect(at("2026-12-05")).toBe("2026-11-01");
    expect(at("2026-12-01")).toBe("2026-11-01");
    expect(at("2026-12-08")).toBe("2026-12-01");
    expect(monthsOf(history("2026-12-05", "2026-10-30", {}))).toEqual([
      "2026-12-01",
      "2026-11-01",
      "2026-10-01",
    ]);
  });

  it("calls a wide gap a change and a narrow one no clear change", () => {
    const row = (december: number) => {
      const data = history("2026-12-18", "2026-11-01", {
        protein: {
          ...record("2026-11-01", "2026-11-30", (n) => 140 + (n % 5) * 8),
          ...record("2026-12-01", "2026-12-17", (n) => december + (n % 5) * 8),
        },
      });
      return monthRow(data, "protein", monthWindow(data, "2026-12-01"));
    };
    expect(monthRowText(row(170))).toBe("30 g more");
    expect(monthRowText(row(110))).toBe("30 g less");
    expect(monthRowText(row(143))).toBe("No clear change");
  });

  it("shows but does not compare a handful of days", () => {
    const data = history("2026-12-18", "2026-11-01", {
      protein: {
        ...record("2026-11-01", "2026-11-04", () => 100),
        ...record("2026-12-01", "2026-12-17", (n) => 180 + n),
      },
    });
    const row = monthRow(data, "protein", monthWindow(data, "2026-12-01"));
    expect(row).toMatchObject({ previous: 100, verdict: "few" });
    expect(monthRowText(row)).toBe("Too few days");
    expect(monthSentence([row])).toMatch(/^Nothing to compare yet/);
  });

  it("gives totals by the week, so 30 and 31 days compare", () => {
    const data = history("2026-12-18", "2026-10-01", {
      training: record("2026-10-01", "2026-12-17", () => 0.5),
    });
    expect(
      monthRow(data, "training", monthWindow(data, "2026-11-01"))
    ).toMatchObject({ previous: 3.5, current: 3.5, verdict: "same" });
  });

  it("does not take a slow drift in many weigh-ins for a change", () => {
    const weighIns = record(
      "2026-11-01",
      "2026-12-17",
      (n) => 82 - n * 0.004 + (n % 2) * 0.6
    );
    const data = history("2026-12-18", "2026-11-01", { weight: weighIns });
    expect(
      monthRow(data, "weight", monthWindow(data, "2026-12-01")).verdict
    ).toBe("same");
  });
});

/** A run of days from a Monday, with both values decided from the day. */
function pairsOf(
  count: number,
  value: (index: number, weekend: boolean) => { a: number; b: number }
): PairedDay[] {
  return daysBetween("2026-08-03", "2026-12-31")
    .slice(0, count)
    .map((day, index) => ({ day, ...value(index, index % 7 >= 5) }));
}

describe("pairs", () => {
  const { sleep, recovery, training, bedtime, tasks } = MEASURES;

  it("says nothing about fewer than twenty days", () => {
    const pairs = pairsOf(19, (n) => ({ a: n, b: n }));
    expect(splitPair(pairs, sleep, recovery)).toBeNull();
    expect(pairSentence(pairs, sleep, recovery, 0)).toBe(
      "Only 19 days have both. That is too few to say anything."
    );
  });

  it("splits by any and none when many days have none", () => {
    const pairs = pairsOf(60, (n) =>
      n % 2 === 0 ? { a: 1, b: 50 + (n % 3) } : { a: 0, b: 70 + (n % 3) }
    );
    expect(pairSentence(pairs, training, recovery, 1)).toBe(
      "On the 30 days with a workout, recovery the next morning averaged 51%; on the 30 without one, 71%. Chance alone would rarely give that gap. It is there on weekdays alone, too."
    );
  });

  it("points out a gap that is only the weekend", () => {
    const pairs = pairsOf(98, (n, weekend) => ({
      a: (weekend ? 1 : -1) + (n % 4) * 0.1,
      b: weekend ? 1 + (n % 3) : 5 + (n % 3),
    }));
    const text = pairSentence(pairs, bedtime, tasks, 0);
    expect(text).toContain("Chance alone would rarely give that gap.");
    expect(text).toContain("On weekdays alone it is");
    expect(text).toMatch(/which chance could give\.$/);
  });

  it("calls an unrelated pair what it is", () => {
    const pairs = pairsOf(100, (n) => ({ a: n % 10, b: 60 + (n % 7) }));
    expect(pairSentence(pairs, sleep, recovery, 0)).toMatch(
      /Chance alone could give that gap\.$/
    );
  });

  it("counts steps the same way and opposite, and skips gaps", () => {
    const up = Array.from({ length: 21 }, (_, index) => index);
    expect(directionSentence(up, up, "week")).toBe(
      "From one week to the next they moved the same way 20 times and opposite ways 0 times. Chance alone would rarely be that uneven."
    );
    expect(directionSentence(up.slice(0, 7), up.slice(0, 7), "day")).toMatch(
      /^Too few days in a row/
    );
    const gaps = up.map((value) => (value % 3 === 0 ? null : value));
    expect(directionSentence(up, gaps, "week")).toMatch(/^Too few weeks/);
  });
});

describe("the calendar", () => {
  it("keeps none apart from the four shades", () => {
    const data = history("2026-12-18", "2026-11-01", {
      tasks: record("2026-11-01", "2026-12-17", (n) => n % 9),
    });
    const shades = shadesFor(data, "tasks");
    expect(shades.hasNone).toBe(true);
    expect(shades.from).toHaveLength(3);
    expect(shadeOf(0, shades)).toBe(0);
    expect(shadeOf(1, shades)).toBe(1);
    expect(shadeOf(8, shades)).toBe(4);
  });

  it("does not repeat a shade when every day is alike", () => {
    const data = history("2026-12-18", "2026-11-01", {
      weight: record("2026-11-01", "2026-12-17", () => 80),
    });
    expect(shadesFor(data, "weight").from).toEqual([]);
    expect(weekendSentence(data, "weight")).toBe(
      "Body weight averaged 80.0 kg on weekdays and weekends alike."
    );
  });
});

it("never gives a reason or advice in any sentence about the sample", () => {
  const data = sampleInsights();
  const keys = Object.keys(data.values) as MeasureKey[];
  expect(data.firstDay).toBe(INSIGHTS_FIRST_DAY);
  const text = [
    ...monthsOf(data).map((month) =>
      monthSentence(
        keys.map((key) => monthRow(data, key, monthWindow(data, month)))
      )
    ),
    ...keys.map((key) => weekendSentence(data, key)),
  ].join(" ");
  expect(text).not.toMatch(
    /because|causes?|improve|should|healthy|risk|NaN|undefined|Infinity/i
  );
});

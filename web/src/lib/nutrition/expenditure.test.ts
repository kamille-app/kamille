import { describe, expect, it } from "vitest";
import { addCalendarDays } from "@/lib/nutrition/calendar";
import {
  computeExpenditure,
  inclusionFor,
  staticExpenditure,
  type IntakeDay,
  type StaticProfile,
} from "@/lib/nutrition/expenditure";

const profile: StaticProfile = {
  sex: "male",
  birthYear: 1990,
  heightCm: 180,
  activityLevel: "moderate",
  initialExpenditureKcal: null,
  minValidDayKcal: 500,
};

function intake(
  start: string,
  days: number,
  calories: number,
  status: IntakeDay["status"] = "normal"
): IntakeDay[] {
  return Array.from({ length: days }, (_, index) => ({
    date: addCalendarDays(start, index),
    caloriesKcal: calories,
    status,
    entryCount: status === "normal" ? 3 : 0,
  }));
}

describe("static expenditure", () => {
  it("uses Mifflin-St Jeor and the activity multiplier", () => {
    // 10*80 + 6.25*180 - 5*36 + 5 = 1750; 1750 * 1.55 = 2712.5
    expect(staticExpenditure(profile, 80, "2026-06-01")).toBe(2713);
  });

  it("prefers an explicit expenditure override", () => {
    expect(
      staticExpenditure(
        { ...profile, initialExpenditureKcal: 2400 },
        80,
        "2026-06-01"
      )
    ).toBe(2400);
  });
});

describe("intake inclusion", () => {
  it("counts fasting as zero and drops incomplete, empty, and partial days", () => {
    expect(
      inclusionFor(
        {
          date: "2026-03-01",
          caloriesKcal: 0,
          status: "fasting",
          entryCount: 0,
        },
        500
      )
    ).toEqual({ included: true, caloriesKcal: 0 });
    expect(
      inclusionFor(
        {
          date: "2026-03-01",
          caloriesKcal: 1800,
          status: "incomplete",
          entryCount: 2,
        },
        500
      ).included
    ).toBe(false);
    expect(
      inclusionFor(
        {
          date: "2026-03-01",
          caloriesKcal: 0,
          status: "normal",
          entryCount: 0,
        },
        500
      ).included
    ).toBe(false);
    expect(
      inclusionFor(
        {
          date: "2026-03-01",
          caloriesKcal: 420,
          status: "normal",
          entryCount: 1,
        },
        500
      ).included
    ).toBe(false);
  });
});

describe("adaptive expenditure", () => {
  const start = "2026-01-01";

  it("stays on the prior during the calibration window", () => {
    const result = computeExpenditure({
      profile,
      weightKg: 80,
      samples: [
        { date: start, weightKg: 80 },
        { date: addCalendarDays(start, 6), weightKg: 80 },
      ],
      intake: intake(start, 7, 2000),
      asOf: addCalendarDays(start, 6),
    });
    expect(result.confidence).toBe("calibrating");
    expect(result.expenditureKcal).toBe(result.staticPriorKcal);
    expect(
      result.series.every((point) => point.confidence === "calibrating")
    ).toBe(true);
  });

  it("moves toward intake when weight is flat and logging is complete", () => {
    const samples = [0, 7, 14, 21].map((offset) => ({
      date: addCalendarDays(start, offset),
      weightKg: 80,
    }));
    const result = computeExpenditure({
      profile,
      weightKg: 80,
      samples,
      intake: intake(start, 22, 2000),
      asOf: addCalendarDays(start, 21),
    });
    expect(result.confidence).toBe("updating");
    expect(result.loggedDaysLast7).toBe(7);
    expect(result.weighInsLast14).toBeGreaterThanOrEqual(2);
    expect(result.expenditureKcal).toBeLessThan(result.staticPriorKcal);
    expect(result.expenditureKcal).toBeGreaterThan(2000);
  });

  describe("on a day that isn't over", () => {
    const today = addCalendarDays(start, 20);
    const estimate = (
      breakfast: Partial<IntakeDay>,
      openFrom: string | undefined
    ) =>
      computeExpenditure({
        profile: { ...profile, initialExpenditureKcal: 2500 },
        weightKg: 80,
        samples: [0, 7, 14, 20].map((offset) => ({
          date: addCalendarDays(start, offset),
          weightKg: 80,
        })),
        intake: [
          ...intake(start, 20, 2500),
          { ...intake(today, 1, 600)[0]!, ...breakfast },
        ],
        asOf: today,
        openFrom,
      });

    it("keeps the estimate after only a breakfast", () => {
      const result = estimate({}, today);
      expect(result.expenditureKcal).toBe(2500);
      expect(result.confidence).toBe("updating");
      expect(result.loggedDaysLast7).toBe(7);
      expect(result.series.at(-1)).toMatchObject({
        date: today,
        included: false,
        intakeKcal: null,
      });
    });

    it("counts the same day once it is over", () => {
      const tomorrow = addCalendarDays(today, 1);
      expect(estimate({}, tomorrow).expenditureKcal).toBe(2446);
      expect(estimate({}, undefined).expenditureKcal).toBe(2446);
    });

    it("counts a day marked as a fast at once", () => {
      const result = estimate({ status: "fasting" }, today);
      expect(result.series.at(-1)).toMatchObject({
        included: true,
        intakeKcal: 0,
      });
      expect(result.expenditureKcal).toBeLessThan(2500);
    });
  });

  it("holds the estimate when the last week is mostly unlogged", () => {
    const logged = intake(start, 16, 2200);
    const result = computeExpenditure({
      profile,
      weightKg: 80,
      samples: [0, 4, 8, 12, 16].map((offset) => ({
        date: addCalendarDays(start, offset),
        weightKg: 80,
      })),
      intake: logged,
      asOf: addCalendarDays(start, 21),
    });
    expect(result.confidence).toBe("holding");
    expect(result.loggedDaysLast7).toBeLessThan(5);
    const updating = result.series.filter(
      (point) => point.confidence === "updating"
    );
    const held = result.series.at(-1)?.expenditureKcal;
    expect(updating.length).toBeGreaterThan(0);
    expect(held).toBe(updating.at(-1)?.expenditureKcal);
  });

  it("treats fasting as zero intake and ignores an incomplete day", () => {
    const days = intake(start, 21, 2100);
    for (let index = 14; index < 21; index += 1) {
      const day = days[index];
      if (!day) {
        continue;
      }
      if (index < 19) {
        day.status = "fasting";
        day.caloriesKcal = 0;
        day.entryCount = 0;
      } else {
        day.status = "incomplete";
        day.caloriesKcal = 3000;
        day.entryCount = 4;
      }
    }
    const result = computeExpenditure({
      profile,
      weightKg: 80,
      samples: [
        { date: start, weightKg: 80 },
        { date: addCalendarDays(start, 7), weightKg: 80 },
        { date: addCalendarDays(start, 14), weightKg: 80 },
        { date: addCalendarDays(start, 20), weightKg: 80 },
      ],
      intake: days,
      asOf: addCalendarDays(start, 20),
    });
    expect(result.confidence).toBe("updating");
    expect(result.impliedKcal).not.toBeNull();
    expect(result.impliedKcal ?? 0).toBeLessThan(1500);
    const incomplete = result.series.at(-1);
    const fasting = result.series.at(-3);
    expect(incomplete?.included).toBe(false);
    expect(incomplete?.intakeKcal).toBeNull();
    expect(fasting?.included).toBe(true);
    expect(fasting?.intakeKcal).toBe(0);
  });
});

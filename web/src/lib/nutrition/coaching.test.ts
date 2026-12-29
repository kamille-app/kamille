import { describe, expect, it } from "vitest";
import {
  atCalorieFloor,
  calorieTarget,
  checkInWaitStart,
  coachedTargets,
  isCheckInDue,
  nextCheckInDate,
  proposeTargets,
  scaleTargets,
  shouldHoldCheckIn,
} from "@/lib/nutrition/coaching";

const current = {
  caloriesKcal: 2500,
  proteinG: 128,
  carbsG: 310,
  fatG: 83,
  fiberG: 35,
};

describe("macro coaching", () => {
  it("sets a maintenance balanced program from body weight", () => {
    const calories = calorieTarget({
      expenditureKcal: 2500,
      goal: "maintain",
      ratePctPerWeek: 0.5,
      weightKg: 80,
      sex: "male",
    });
    expect(calories).toBe(2500);
    expect(
      coachedTargets({
        caloriesKcal: calories,
        weightKg: 80,
        proteinLevel: "moderate",
        macroSplit: "balanced",
      })
    ).toEqual({
      caloriesKcal: 2500,
      proteinG: 128,
      carbsG: 310,
      fatG: 83,
      fiberG: 35,
    });
  });

  it("caps an aggressive cut and respects the calorie floor", () => {
    expect(
      calorieTarget({
        expenditureKcal: 2500,
        goal: "lose",
        ratePctPerWeek: 2,
        weightKg: 80,
        sex: "male",
      })
    ).toBe(1620);
    expect(
      calorieTarget({
        expenditureKcal: 1400,
        goal: "lose",
        ratePctPerWeek: 1,
        weightKg: 55,
        sex: "female",
      })
    ).toBe(1200);
  });

  it("caps keto carbohydrates and scales manual targets", () => {
    const keto = coachedTargets({
      caloriesKcal: 2000,
      weightKg: 80,
      proteinLevel: "high",
      macroSplit: "keto",
    });
    expect(keto.carbsG).toBeLessThanOrEqual(40);
    expect(keto.proteinG).toBe(160);
    expect(
      scaleTargets(
        {
          caloriesKcal: 1650,
          proteinG: 100,
          carbsG: 200,
          fatG: 50,
          fiberG: 20,
        },
        2000
      )
    ).toEqual({
      caloriesKcal: 2000,
      proteinG: 121,
      carbsG: 242,
      fatG: 61,
      fiberG: 28,
    });
  });

  it("opens a weekly check-in on or after the chosen weekday and holds when adherence is low", () => {
    expect(
      isCheckInDue({
        today: "2026-03-04",
        checkinDayOfWeek: 1,
        programStartedOn: "2026-02-01",
        lastScheduledFor: null,
      })
    ).toEqual({ due: true, scheduledFor: "2026-03-02" });
    expect(
      isCheckInDue({
        today: "2026-03-01",
        checkinDayOfWeek: 1,
        programStartedOn: "2026-02-01",
        lastScheduledFor: null,
      }).due
    ).toBe(false);
    expect(
      isCheckInDue({
        today: "2026-03-04",
        checkinDayOfWeek: 1,
        programStartedOn: "2026-03-01",
        lastScheduledFor: null,
      }).due
    ).toBe(false);
    expect(
      isCheckInDue({
        today: "2026-03-04",
        checkinDayOfWeek: 1,
        programStartedOn: "2026-02-01",
        lastScheduledFor: "2026-03-02",
      }).due
    ).toBe(false);
    expect(
      shouldHoldCheckIn({
        loggedDays: 3,
        weighInDays: 2,
        confidence: "updating",
      })
    ).toBe(true);
    expect(
      shouldHoldCheckIn({
        loggedDays: 6,
        weighInDays: 2,
        confidence: "holding",
      })
    ).toBe(true);
  });

  it("keeps current targets on a hold and recomputes them when the check-in can update", () => {
    const held = proposeTargets({
      mode: "coached",
      hold: true,
      current,
      expenditureKcal: 2300,
      goal: "lose",
      ratePctPerWeek: 0.5,
      weightKg: 80,
      sex: "male",
      proteinLevel: "moderate",
      macroSplit: "balanced",
    });
    expect(held).toEqual(current);
    const proposed = proposeTargets({
      mode: "coached",
      hold: false,
      current,
      expenditureKcal: 2500,
      goal: "maintain",
      ratePctPerWeek: 0,
      weightKg: 80,
      sex: "male",
      proteinLevel: "high",
      macroSplit: "low_fat",
    });
    expect(proposed.proteinG).toBe(160);
    expect(proposed.caloriesKcal).toBe(2500);
    expect(proposed.fatG).toBeLessThan(current.fatG);
  });
});

describe("check-in weekday", () => {
  // Check-in day Monday. First program 2026-12-09 (a Wednesday). The
  // 2026-12-14 check-in became due on 2026-12-16 and was accepted that day,
  // which wrote a new program starting 2026-12-16 just before the decision.
  const decidedAt = new Date("2026-12-16T18:30:00.250Z");
  const acceptedProgramCreatedAt = new Date("2026-12-16T18:30:00.200Z");

  it("makes the first check-in wait seven days from the program start", () => {
    const wait = checkInWaitStart({
      programStartedOn: "2026-12-09",
      programCreatedAt: new Date("2026-12-09T12:00:00Z"),
      lastDecidedAt: null,
    });
    expect(wait).toBe("2026-12-09");
    for (const today of ["2026-12-14", "2026-12-15"]) {
      expect(
        isCheckInDue({
          today,
          checkinDayOfWeek: 1,
          programStartedOn: wait,
          lastScheduledFor: null,
        }).due
      ).toBe(false);
    }
    expect(
      isCheckInDue({
        today: "2026-12-16",
        checkinDayOfWeek: 1,
        programStartedOn: wait,
        lastScheduledFor: null,
      })
    ).toEqual({ due: true, scheduledFor: "2026-12-14" });
  });

  it("does not restart the wait when a check-in is accepted", () => {
    const wait = checkInWaitStart({
      programStartedOn: "2026-12-16",
      programCreatedAt: acceptedProgramCreatedAt,
      lastDecidedAt: decidedAt,
    });
    expect(wait).toBeNull();
    expect(
      isCheckInDue({
        today: "2026-12-20",
        checkinDayOfWeek: 1,
        programStartedOn: wait,
        lastScheduledFor: "2026-12-14",
      }).due
    ).toBe(false);
    expect(
      isCheckInDue({
        today: "2026-12-21",
        checkinDayOfWeek: 1,
        programStartedOn: wait,
        lastScheduledFor: "2026-12-14",
      })
    ).toEqual({ due: true, scheduledFor: "2026-12-21" });
  });

  it("counts a program written in the same millisecond as the decision", () => {
    expect(
      checkInWaitStart({
        programStartedOn: "2026-12-16",
        programCreatedAt: decidedAt,
        lastDecidedAt: decidedAt,
      })
    ).toBeNull();
  });

  it("restarts the wait when the person changes the plan afterwards", () => {
    const wait = checkInWaitStart({
      programStartedOn: "2026-12-17",
      programCreatedAt: new Date("2026-12-17T09:00:00Z"),
      lastDecidedAt: decidedAt,
    });
    expect(wait).toBe("2026-12-17");
    expect(
      isCheckInDue({
        today: "2026-12-21",
        checkinDayOfWeek: 1,
        programStartedOn: wait,
        lastScheduledFor: "2026-12-14",
      }).due
    ).toBe(false);
    expect(
      isCheckInDue({
        today: "2026-12-24",
        checkinDayOfWeek: 1,
        programStartedOn: wait,
        lastScheduledFor: "2026-12-14",
      })
    ).toEqual({ due: true, scheduledFor: "2026-12-21" });
  });
});

it("finds the next check-in on the weekday, or when the wait is over", () => {
  // A Thursday; check-ins are on Mondays.
  const thursday = {
    today: "2026-12-24",
    checkinDayOfWeek: 1,
    programStartedOn: null,
    lastScheduledFor: "2026-12-21",
  };
  expect(nextCheckInDate(thursday)).toBe("2026-12-28");
  expect(nextCheckInDate({ ...thursday, programStartedOn: "2026-12-23" })).toBe(
    "2026-12-30"
  );
  expect(nextCheckInDate({ ...thursday, checkinDayOfWeek: 0 })).toBe(
    "2026-12-27"
  );
});

it("knows when a rate needs less than the lowest target", () => {
  const input = {
    expenditureKcal: 1800,
    goal: "lose",
    ratePctPerWeek: 0.25,
    weightKg: 80,
    sex: "male",
  } as const;
  expect(atCalorieFloor(input)).toBe(false);
  expect(atCalorieFloor({ ...input, ratePctPerWeek: 1 })).toBe(true);
  expect(calorieTarget({ ...input, ratePctPerWeek: 1 })).toBe(1500);
});

import { describe, expect, it } from "vitest";
import { addCalendarDays } from "@/lib/nutrition/calendar";
import {
  goalProgress,
  goalRuns,
  pastGoal,
  type StoredGoal,
} from "@/lib/nutrition/goal-progress";
import type { TrendPoint } from "@/lib/nutrition/trend-weight";

const TODAY = "2026-12-24";

/** A weigh-in every other day, going evenly from one weight to the other. */
function trend(from: string, days: number, start: number, end: number) {
  const points: TrendPoint[] = [];
  for (let day = 0; day <= days; day += 2) {
    const kg = start + ((end - start) * day) / days;
    points.push({
      date: addCalendarDays(from, day),
      weightKg: kg,
      trendKg: kg,
    });
  }
  return points;
}

const goal = (change: Partial<StoredGoal> = {}): StoredGoal => ({
  goalType: "lose",
  ratePctPerWeek: 0.4,
  targetWeightKg: 76,
  startedOn: "2026-12-02",
  endedOn: null,
  ...change,
});
const losing = trend("2026-12-02", 22, 80.4, 79.3);

const progress = (
  change: Partial<StoredGoal> = {},
  series = losing,
  atCalorieFloor = false
) => goalProgress({ goal: goal(change), series, today: TODAY, atCalorieFloor });

describe("the current goal", () => {
  it("knows start, now, the planned rate and an estimated date", () => {
    const seen = progress();
    expect(seen).toMatchObject({
      startWeightKg: 80.4,
      trendOn: TODAY,
      ratePctPerWeek: 0.4,
      noEstimate: null,
      // 3.3 kg at 0.4% a week is ten and a half weeks.
      estimatedOn: "2027-03-09",
    });
    expect(seen.trendWeightKg).toBeCloseTo(79.3);
    expect(seen.weeklyChangeKg).toBeCloseTo(-0.317, 3);
  });

  it("estimates a gain too, at the rate that is used", () => {
    const seen = progress(
      { goalType: "gain", ratePctPerWeek: 2, targetWeightKg: 72 },
      trend("2026-12-02", 22, 69, 70)
    );
    // Not 2%: at most 0.5% is used for gaining.
    expect(seen.ratePctPerWeek).toBe(0.5);
    expect(seen.weeklyChangeKg).toBeCloseTo(0.35);
    expect(seen.estimatedOn).toBe("2027-02-02");
  });

  it.each([
    ["maintaining", { goalType: "maintain", ratePctPerWeek: 0 }, losing],
    ["no_goal_weight", { targetWeightKg: null }, losing],
    ["few_weigh_ins", {}, []],
    // Weighed, but not lately.
    ["few_weigh_ins", {}, trend("2026-11-01", 20, 80.4, 79.3)],
    ["reached", {}, trend("2026-12-02", 22, 78, 75.9)],
    // 76.04 shows as 76.0.
    ["reached", {}, trend("2026-12-02", 22, 78, 76.04)],
    ["other_side", { targetWeightKg: 85 }, losing],
    ["moving_away", {}, trend("2026-12-02", 22, 79.3, 80.4)],
    ["slow_rate", { ratePctPerWeek: 0 }, losing],
    ["slow_rate", { ratePctPerWeek: 0.01 }, losing],
  ] as Array<[string, Partial<StoredGoal>, TrendPoint[]]>)(
    "gives no date when %s",
    (reason, change, series) => {
      expect(progress(change, series)).toMatchObject({
        estimatedOn: null,
        noEstimate: reason,
      });
    }
  );

  it("gives no date when the calories can't go low enough", () => {
    expect(progress({}, losing, true)).toMatchObject({
      estimatedOn: null,
      noEstimate: "calorie_floor",
    });
  });

  it("does not hold a rise from before the goal against it", () => {
    const rose = trend("2026-11-20", 32, 78, 81);
    expect(progress({ startedOn: "2026-12-21" }, rose).noEstimate).toBeNull();
  });

  it("has no start weight when no weigh-in was near", () => {
    expect(progress({ startedOn: "2026-10-01" }).startWeightKg).toBeNull();
  });
});

describe("stored goals as the person's goals", () => {
  const rows = (...changes: Partial<StoredGoal>[]) => changes.map(goal);

  it("carries a goal on through a new rate and a new goal weight", () => {
    const runs = goalRuns(
      rows(
        {
          targetWeightKg: null,
          startedOn: "2026-12-02",
          endedOn: "2026-12-10",
        },
        {
          ratePctPerWeek: 0.7,
          targetWeightKg: 77,
          startedOn: "2026-12-10",
          endedOn: "2026-12-20",
        },
        { startedOn: "2026-12-20" }
      ),
      losing
    );
    expect(runs).toEqual([goal()]);
  });

  it("starts another when it turns around, and drops one changed the same day", () => {
    const maintain = {
      goalType: "maintain",
      ratePctPerWeek: 0,
      targetWeightKg: null,
      startedOn: "2026-09-01",
      endedOn: "2026-12-02",
    } as const;
    const runs = goalRuns(
      rows(
        maintain,
        { goalType: "gain", startedOn: "2026-12-02", endedOn: "2026-12-02" },
        {}
      ),
      losing
    );
    expect(runs).toEqual([goal(maintain), goal()]);
  });

  it("starts another when the first goal weight was reached", () => {
    const series = trend("2026-11-02", 52, 80, 74);
    const first = { startedOn: "2026-11-02", endedOn: "2026-12-20" };
    const next = { targetWeightKg: 72, startedOn: "2026-12-20" };
    const runs = goalRuns(rows(first, next), series);
    expect(runs).toEqual([goal(first), goal(next)]);
    expect(
      pastGoal({ ...goal(first), endedOn: first.endedOn }, series)
    ).toMatchObject({ startWeightKg: 80, reached: true });
  });
});

describe("a past goal", () => {
  const past = { ...goal({ goalType: "maintain", targetWeightKg: null }) };
  it("has the weights near its two days", () => {
    const series = trend("2026-09-01", 90, 79.8, 80.4);
    expect(
      pastGoal(
        { ...past, startedOn: "2026-09-01", endedOn: "2026-12-01" },
        series
      )
    ).toMatchObject({
      startWeightKg: 79.8,
      endWeightKg: expect.closeTo(80.4, 5),
      reached: false,
    });
  });

  it("does not make up weights", () => {
    const old = trend("2026-05-01", 20, 82, 81);
    const during = { ...past, startedOn: "2026-09-01", endedOn: "2026-12-01" };
    expect(pastGoal(during, old)).toMatchObject({
      startWeightKg: null,
      endWeightKg: null,
    });
    // One weigh-in is the start, not also the end.
    expect(
      pastGoal(
        { ...past, startedOn: "2026-12-02", endedOn: "2026-12-08" },
        losing.slice(0, 1)
      )
    ).toMatchObject({ startWeightKg: 80.4, endWeightKg: null });
  });
});

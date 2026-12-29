import { describe, expect, it } from "vitest";
import { type GoalInput, goalView } from "@/lib/weekly-goals/weeks";

const WEEK = "2026-12-21";
const view = (counts: Record<string, number>, more: Partial<GoalInput> = {}) =>
  goalView({
    on: true,
    week: WEEK,
    counts: new Map(Object.entries(counts)),
    since: Object.keys(counts).sort()[0] ?? null,
    targetFor: () => 3,
    paused: new Set(),
    ...more,
  });
const states = (goal: ReturnType<typeof view>) =>
  goal.weeks.map((week) => week.state);

describe("goalView", () => {
  it("counts weeks in a row, and this one once it is reached", () => {
    const past = { "2026-12-07": 3, "2026-12-14": 4 };
    expect(view({ ...past, [WEEK]: 2 })).toMatchObject({ streak: 2, count: 2 });
    expect(view({ ...past, [WEEK]: 3 })).toMatchObject({ streak: 3, count: 3 });
  });

  it("does not call this week missed before it is over", () => {
    expect(states(view({ "2026-12-14": 3 })).at(-1)).toBe("open");
  });

  it("starts again after a missed week", () => {
    const goal = view({ "2026-11-30": 3, "2026-12-07": 1, "2026-12-14": 3 });
    expect(goal.streak).toBe(1);
    expect(states(goal).slice(-4)).toEqual(["hit", "missed", "hit", "open"]);
  });

  it("neither adds nor ends a streak with a paused week", () => {
    const counts = { "2026-12-07": 3, "2026-12-14": 0, [WEEK]: 3 };
    expect(view(counts).streak).toBe(1);
    const paused = new Set(["2026-12-14"]);
    expect(view(counts, { paused }).streak).toBe(2);
    // One that was reached does not add either.
    expect(view({ ...counts, "2026-12-14": 5 }, { paused }).streak).toBe(2);
  });

  it("shows no missed weeks to someone who just began", () => {
    const fresh = view({}, { since: null });
    expect(fresh).toMatchObject({ streak: 0, count: 0 });
    expect(new Set(states(fresh).slice(0, -1))).toEqual(new Set(["none"]));
    // The week they began in may have been half over.
    const second = view({ "2026-12-14": 1 });
    expect(states(second).slice(-3)).toEqual(["none", "none", "open"]);
  });

  it("goes on past the 12 weeks it shows", () => {
    const counts: Record<string, number> = {};
    for (let index = 1; index <= 20; index++) {
      const day = new Date(Date.UTC(2026, 11, 21 - index * 7));
      counts[day.toISOString().slice(0, 10)] = 3;
    }
    const goal = view(counts);
    expect(goal.weeks).toHaveLength(12);
    expect(goal.streak).toBe(20);
  });

  it("measures each week against its own number", () => {
    const goal = view(
      { "2026-12-07": 3, "2026-12-14": 3, [WEEK]: 3 },
      { targetFor: (week) => (week === WEEK ? 5 : 3) }
    );
    expect(goal).toMatchObject({ target: 5, streak: 2 });
    expect(states(goal).at(-1)).toBe("open");
  });

  it("is off without a number", () => {
    const goal = view({ [WEEK]: 3 }, { targetFor: () => null });
    expect(goal).toMatchObject({ on: false, target: null, streak: 0 });
    expect(view({}, { targetFor: () => 0 }).target).toBeNull();
  });

  it("does not take an unknown week for a missed one", () => {
    const goal = view(
      { "2026-12-14": 3 },
      { since: undefined, reached: (week) => week === "2026-12-07" }
    );
    expect(states(goal).slice(-4)).toEqual(["none", "hit", "hit", "open"]);
    expect(goal.streak).toBe(2);
    expect(goal.weeks.at(-3)?.count).toBeNull();
  });
});

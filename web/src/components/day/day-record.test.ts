// @vitest-environment node
import { describe, expect, it } from "vitest";
import { days } from "@/components/landing/sample-week";
import {
  type DayRecord,
  dayIsEmpty,
  dayMoments,
  dayParts,
  dayStory,
  foodTotals,
  listening,
} from "./day-record";
import { SAMPLE_DAY, sampleDay } from "./sample-days";

const blank = sampleDay("2026-05-11");
const with_ = (part: Partial<DayRecord>): DayRecord => ({ ...blank, ...part });
const kinds = (day: DayRecord) =>
  dayMoments(day).map(({ kind, at }) => `${at} ${kind}`);

function food(at: string, foodName = "Soup"): DayRecord["food"][number] {
  return {
    id: `${at}-${foodName}`,
    loggedHour: Number(at.slice(0, 2)),
    loggedMinute: Number(at.slice(3)),
    foodName,
    servingLabel: null,
    caloriesKcal: 100,
    proteinG: 1,
    carbsG: 1,
    fatG: 1,
  };
}

function water(...times: string[]): DayRecord["fluid"] {
  return {
    unit: "ml",
    goalMl: 2000,
    waterMl: 250 * times.length,
    drinksMl: 0,
    totalMl: 250 * times.length,
    water: times.map((at) => ({
      id: at,
      loggedHour: Number(at.slice(0, 2)),
      loggedMinute: Number(at.slice(3)),
      volumeMl: 250,
    })),
  };
}

describe("dayMoments", () => {
  it("puts Sophie's Tuesday in the order it happened", () => {
    expect(kinds(sampleDay(SAMPLE_DAY))).toEqual([
      "06:58 woke",
      "07:20 meal",
      "08:14 workout",
      "08:42 music",
      "08:50 water",
      "09:10 meal",
      "09:35 tasks",
      "12:45 meal",
      "16:05 meal",
      "17:20 tasks",
      "19:30 meal",
      "21:05 tasks",
      "21:20 music",
    ]);
  });

  it("adds water to a meal nearby, across the hour, at the meal's own time", () => {
    const [meal, later] = dayMoments(
      with_({ food: [food("12:55")], fluid: water("12:45", "13:00", "13:20") })
    );
    expect(meal).toMatchObject({ kind: "meal", at: "12:55", waterMl: 500 });
    expect(later).toEqual({ kind: "water", at: "13:20", ml: 250 });
  });

  it("keeps the foods of one hour together, from the first of them", () => {
    const moments = dayMoments(
      with_({ food: [food("09:40"), food("09:05", "Tea"), food("10:00")] })
    );
    expect(moments.map(({ at }) => at)).toEqual(["09:05", "10:00"]);
    expect(moments[0]).toMatchObject({
      foods: [{ foodName: "Soup" }, { foodName: "Tea" }],
    });
  });

  it("joins tasks done in a row, but not over something else or a new part", () => {
    const task = (at: string) => ({ id: at, content: at, at });
    const day = with_({
      tasksDone: ["09:00", "09:30", "11:00", "11:30", "12:10"].map(task),
      food: [food("10:00")],
    });
    expect(kinds(day)).toEqual([
      "09:00 tasks",
      "10:00 meal",
      "11:00 tasks",
      "12:10 tasks",
    ]);
    // Reading a day twice does not change it.
    expect(kinds(day)).toEqual(kinds(day));
  });

  it("leaves out a night whose times are not known", () => {
    const sleep = {
      wokeAt: null,
      asleepMin: 400,
      recovery: 60,
      strain: null,
      steps: null,
    };
    expect(dayMoments(with_({ sleep }))).toEqual([]);
    expect(dayIsEmpty(with_({ sleep }))).toBe(false);
  });
});

it("splits listening at a long pause and names who was heard most", () => {
  expect(
    listening([
      { artist: "A", at: "10:20" },
      { artist: "B", at: "10:00" },
      { artist: "B", at: "10:04" },
      { artist: "A", at: "10:51" },
    ])
  ).toEqual([
    { kind: "music", at: "10:00", until: "10:20", artist: "B", songs: 3 },
    { kind: "music", at: "10:51", until: "10:51", artist: "A", songs: 1 },
  ]);
});

describe("dayParts", () => {
  const parts = (day: DayRecord) =>
    dayParts(dayMoments(day)).map(({ part, rows }) => [
      part,
      ...rows.map((row) =>
        row.kind === "quiet" ? `quiet ${row.until}` : row.moment.at
      ),
    ]);

  it("names the gaps of three hours and more", () => {
    expect(
      parts(with_({ food: [food("01:00"), food("09:00"), food("11:59")] }))
    ).toEqual([
      ["Night", "01:00", "quiet 09:00"],
      ["Morning", "09:00", "11:59"],
    ]);
  });

  it("counts a gap from the end of a workout", () => {
    const workout = {
      id: "ride",
      title: "Ride",
      sport: "ride",
      at: "13:00",
      durationSec: 7200,
      distanceM: 50_000,
      setCount: 0,
    };
    expect(
      parts(with_({ workouts: [workout], food: [food("17:30")] }))
    ).toEqual([["Afternoon", "13:00", "17:30"]]);
  });
});

describe("dayStory", () => {
  it("says what the landing page's days say", () => {
    expect(dayStory(sampleDay("2026-05-12"), "km")).toBe(
      "You ran 5.2 km in 28 minutes and finished 5 of 6 tasks."
    );
    expect(dayStory(sampleDay("2026-05-13"), "km")).toBe(
      "You trained for 45 minutes and finished 3 of 4 tasks."
    );
    expect(dayStory(sampleDay("2026-05-14"), "mi")).toBe(
      "You rode 12.2 mi in 55 minutes and finished all 4 tasks."
    );
    expect(dayStory(sampleDay("2026-05-15"), "km")).toBe(
      "You slept 6h 30m and finished 2 of 3 tasks."
    );
    expect(dayStory(sampleDay("2026-05-10"), "km")).toBe(
      "You finished 1 task."
    );
  });

  it("says nothing when there is nothing to say", () => {
    expect(dayStory(blank, "km")).toBeNull();
    expect(dayStory(with_({ food: [food("09:00")] }), "km")).toBeNull();
    expect(dayIsEmpty(blank)).toBe(true);
  });
});

it("keeps the sample days equal to the landing page's", () => {
  for (const [date, sample] of [
    ["2026-05-12", days[0]!],
    ["2026-05-13", days[1]!],
    ["2026-05-14", days[2]!],
  ] as const) {
    const day = sampleDay(date);
    expect(`${foodTotals(day.food).proteinG} g`, date).toBe(sample.protein);
    expect(day.tasksDone.length + day.tasksOpen.length).toBe(sample.totalTasks);
    expect(day.workouts[0]!.title).toBe(sample.activity.title);
    expect(day.plays[0]!.artist).toBe(sample.artist);
  }
});

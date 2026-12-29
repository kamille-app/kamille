import { describe, expect, it } from "vitest";
import { ValidationError } from "@/lib/validation";
import {
  activityLocalDate,
  assembleTrainingWeek,
  averageRecovery,
  clampWeekStart,
  dashboardDefaultWeekStart,
  isLiftingActivity,
  pickWhoopForLocalDate,
  resolveTrainingWeekBounds,
  summarizeLane,
  trainingWeekQueryRange,
  weekDates,
  weekStartMonday,
  whoopBadgeForActivity,
  whoopSignalForDay,
  type TrainingWeekInput,
  type WeekActivity,
  type WhoopCycleRef,
} from "@/lib/training-week/assemble";
import {
  parseRequestedTimeZone,
  parseWeekField,
} from "@/lib/training-week/input";

const viewer = "user-me";
const other = "user-other";
const monday = "2026-03-02";

function cycle(
  userId: string,
  localDate: string,
  startTime: string,
  recoveryScore: number | null,
  strain: number | string | null,
  stepCount?: number | null
): WhoopCycleRef {
  return { userId, localDate, startTime, recoveryScore, strain, stepCount };
}

const quietWhoop = {
  sleepPerformance: null,
  timeAsleepMin: null,
  caloriesBurnedKcal: null,
};

function activity(
  overrides: Partial<WeekActivity> & Pick<WeekActivity, "id">
): WeekActivity {
  return {
    userId: viewer,
    providerSlug: "strava",
    sport: "run",
    title: "Activity",
    startTime: "2026-03-02T15:00:00.000Z",
    durationSec: 1800,
    distanceM: 5000,
    setCount: 0,
    exerciseCount: 0,
    volumeKg: 0,
    ...overrides,
  };
}

function weekInput(
  overrides: Partial<TrainingWeekInput> = {}
): TrainingWeekInput {
  return {
    viewerId: viewer,
    timeZone: "America/New_York",
    weekStart: monday,
    // The following week, so an explicit Monday stays a past calendar week.
    now: new Date("2026-03-11T15:00:00.000Z"),
    connections: {
      strava: "connected",
      hevy: "connected",
      whoop: "connected",
    },
    activities: [],
    cycles: [],
    ...overrides,
  };
}

describe("whoop join", () => {
  const sameDay = cycle(
    viewer,
    monday,
    "2026-03-02T11:00:00.000Z",
    72,
    "14.20"
  );

  it("matches a cycle on the same local date", () => {
    expect(pickWhoopForLocalDate([sameDay], viewer, monday)).toEqual({
      recoveryScore: 72,
      strain: 14.2,
    });
    expect(
      activityLocalDate("2026-03-02T15:00:00.000Z", "America/New_York")
    ).toBe(monday);
    expect(
      whoopBadgeForActivity({
        cycles: [sameDay],
        activityUserId: viewer,
        viewerId: viewer,
        localDate: activityLocalDate(
          "2026-03-02T15:00:00.000Z",
          "America/New_York"
        ),
      })
    ).toEqual({ recoveryScore: 72, strain: 14.2 });
  });

  it("does not match a cycle on a different local date", () => {
    const nextDay = cycle(
      viewer,
      "2026-03-03",
      "2026-03-03T11:00:00.000Z",
      80,
      9
    );
    expect(pickWhoopForLocalDate([nextDay], viewer, monday)).toBeNull();
    expect(
      activityLocalDate("2026-03-02T03:30:00.000Z", "America/New_York")
    ).toBe("2026-03-01");
    expect(
      whoopBadgeForActivity({
        cycles: [sameDay],
        activityUserId: viewer,
        viewerId: viewer,
        localDate: "2026-03-01",
      })
    ).toBeNull();
  });

  it("omits the badge when the local date has no cycle", () => {
    expect(
      whoopBadgeForActivity({
        cycles: [sameDay],
        activityUserId: viewer,
        viewerId: viewer,
        localDate: "2026-03-05",
      })
    ).toBeNull();
    expect(
      whoopBadgeForActivity({
        cycles: [cycle(viewer, monday, "2026-03-02T11:00:00.000Z", null, null)],
        activityUserId: viewer,
        viewerId: viewer,
        localDate: monday,
      })
    ).toBeNull();
  });

  it("never matches another user's cycle", () => {
    const foreign = cycle(other, monday, "2026-03-02T11:00:00.000Z", 99, 21);
    expect(pickWhoopForLocalDate([foreign], viewer, monday)).toBeNull();
    expect(
      whoopBadgeForActivity({
        cycles: [foreign, sameDay],
        activityUserId: other,
        viewerId: viewer,
        localDate: monday,
      })
    ).toBeNull();
  });

  it("prefers the latest cycle by start time when a date has more than one", () => {
    const earlier = cycle(viewer, monday, "2026-03-02T08:00:00.000Z", 40, 5);
    const later = cycle(viewer, monday, "2026-03-02T18:00:00.000Z", 72, 14.2);
    expect(pickWhoopForLocalDate([earlier, later], viewer, monday)).toEqual({
      recoveryScore: 72,
      strain: 14.2,
    });
    expect(pickWhoopForLocalDate([later, earlier], viewer, monday)).toEqual({
      recoveryScore: 72,
      strain: 14.2,
    });
  });
});

describe("whoop day steps", () => {
  it("takes the day's steps from its latest cycle", () => {
    const earlier = cycle(
      viewer,
      monday,
      "2026-03-02T08:00:00.000Z",
      40,
      5,
      900
    );
    const later = cycle(
      viewer,
      monday,
      "2026-03-02T18:00:00.000Z",
      72,
      14.2,
      8234
    );
    expect(
      whoopSignalForDay({
        cycles: [later, earlier],
        viewerId: viewer,
        localDate: monday,
      })
    ).toEqual({
      recoveryScore: 72,
      strain: 14.2,
      stepCount: 8234,
      ...quietWhoop,
    });
  });

  it("keeps a day that has steps but no scores yet", () => {
    expect(
      whoopSignalForDay({
        cycles: [
          cycle(viewer, monday, "2026-03-02T11:00:00.000Z", null, null, 3120),
        ],
        viewerId: viewer,
        localDate: monday,
      })
    ).toEqual({
      recoveryScore: null,
      strain: null,
      stepCount: 3120,
      ...quietWhoop,
    });
  });

  it("leaves steps empty when Whoop has none and never reads another user", () => {
    expect(
      whoopSignalForDay({
        cycles: [cycle(viewer, monday, "2026-03-02T11:00:00.000Z", 60, 9)],
        viewerId: viewer,
        localDate: monday,
      })
    ).toEqual({
      recoveryScore: 60,
      strain: 9,
      stepCount: null,
      ...quietWhoop,
    });
    expect(
      whoopSignalForDay({
        cycles: [
          cycle(other, monday, "2026-03-02T11:00:00.000Z", 60, 9, 12000),
        ],
        viewerId: viewer,
        localDate: monday,
      })
    ).toBeNull();
    expect(
      whoopSignalForDay({
        cycles: [cycle(viewer, monday, "2026-03-02T11:00:00.000Z", null, null)],
        viewerId: viewer,
        localDate: monday,
      })
    ).toBeNull();
  });

  it("does not add steps to an activity's badge", () => {
    expect(
      whoopBadgeForActivity({
        cycles: [
          cycle(viewer, monday, "2026-03-02T11:00:00.000Z", 72, 14.2, 8234),
        ],
        activityUserId: viewer,
        viewerId: viewer,
        localDate: monday,
      })
    ).toEqual({ recoveryScore: 72, strain: 14.2 });
  });

  it("keeps sleep and calories burned from the latest cycle", () => {
    const signal = whoopSignalForDay({
      cycles: [
        {
          ...cycle(viewer, monday, "2026-03-02T11:00:00.000Z", 72, 14.2, 8234),
          sleepPerformance: 86.4,
          inBedMilli: 7 * 3_600_000 + 40 * 60_000,
          awakeMilli: 20 * 60_000,
          kilojoule: 4184,
        },
      ],
      viewerId: viewer,
      localDate: monday,
    });
    expect(signal).toMatchObject({
      recoveryScore: 72,
      sleepPerformance: 86.4,
      timeAsleepMin: 7 * 60 + 20,
      caloriesBurnedKcal: 1000,
    });
  });

  it("uses in-bed time when Whoop has no awake split", () => {
    const signal = whoopSignalForDay({
      cycles: [
        {
          ...cycle(viewer, monday, "2026-03-02T11:00:00.000Z", null, null),
          inBedMilli: 8 * 3_600_000,
        },
      ],
      viewerId: viewer,
      localDate: monday,
    });
    expect(signal?.timeAsleepMin).toBe(8 * 60);
    expect(signal?.recoveryScore).toBeNull();
  });
});

describe("recovery average", () => {
  it("ignores null scores", () => {
    expect(averageRecovery([72, null, 80, undefined])).toBe(76);
    expect(averageRecovery([null, undefined])).toBeNull();
    expect(averageRecovery([])).toBeNull();
  });
});

describe("provider lanes", () => {
  it("treats a disconnected provider as distinct from a connected provider with zero activities", () => {
    expect(summarizeLane("disconnected", 0)).toEqual({
      connection: "disconnected",
      count: 0,
      kind: "disconnected",
    });
    expect(summarizeLane("connected", 0)).toEqual({
      connection: "connected",
      count: 0,
      kind: "empty",
    });

    const disconnected = assembleTrainingWeek(
      weekInput({
        connections: {
          strava: "disconnected",
          hevy: "disconnected",
          whoop: "disconnected",
        },
      })
    );
    const connectedEmpty = assembleTrainingWeek(weekInput());

    expect(disconnected.summary.cardio.kind).toBe("disconnected");
    expect(disconnected.summary.lifting.kind).toBe("disconnected");
    expect(disconnected.summary.recovery).toEqual({
      connection: "disconnected",
      average: null,
    });
    expect(disconnected.days[0]?.cardio.activities).toEqual([]);
    expect(connectedEmpty.summary.cardio.kind).toBe("empty");
    expect(connectedEmpty.summary.lifting.kind).toBe("empty");
    expect(connectedEmpty.summary.recovery).toEqual({
      connection: "connected",
      average: null,
    });
    expect(connectedEmpty.summary.cardio.kind).not.toBe(
      disconnected.summary.cardio.kind
    );
  });

  it("classifies lifting by provider and sport", () => {
    expect(isLiftingActivity({ providerSlug: "hevy", sport: "strength" })).toBe(
      true
    );
    expect(isLiftingActivity({ providerSlug: null, sport: "strength" })).toBe(
      true
    );
    expect(isLiftingActivity({ providerSlug: null, sport: "run" })).toBe(false);
    expect(isLiftingActivity({ providerSlug: null, sport: "other" })).toBe(
      false
    );
    expect(
      isLiftingActivity({ providerSlug: "strava", sport: "strength" })
    ).toBe(false);
  });

  it("counts manual strength sessions in the lifting lane without Hevy", () => {
    const week = assembleTrainingWeek(
      weekInput({
        connections: {
          strava: "disconnected",
          hevy: "disconnected",
          whoop: "disconnected",
        },
        activities: [
          activity({
            id: "push-day",
            providerSlug: null,
            sport: "strength",
            title: "Push day",
            startTime: "2026-03-03T15:00:00.000Z",
            distanceM: null,
            setCount: 12,
            exerciseCount: 4,
            volumeKg: 5400,
          }),
          activity({
            id: "manual-run",
            providerSlug: null,
            sport: "run",
            startTime: "2026-03-03T22:00:00.000Z",
          }),
        ],
      })
    );

    const tuesday = week.days[1];
    expect(tuesday?.lifting.workouts).toEqual([
      {
        id: "push-day",
        title: "Push day",
        setCount: 12,
        exerciseCount: 4,
        volumeKg: 5400,
      },
    ]);
    expect(tuesday?.cardio.activities.map((item) => item.id)).toEqual([
      "manual-run",
    ]);
    expect(week.summary.lifting).toEqual({
      connection: "disconnected",
      count: 1,
      kind: "disconnected",
    });
    expect(week.summary.cardio.count).toBe(1);
  });

  it("counts Hevy and manual strength sessions together", () => {
    const week = assembleTrainingWeek(
      weekInput({
        activities: [
          activity({
            id: "hevy-pull",
            providerSlug: "hevy",
            sport: "strength",
            startTime: "2026-03-02T15:00:00.000Z",
          }),
          activity({
            id: "manual-legs",
            providerSlug: null,
            sport: "strength",
            startTime: "2026-03-04T15:00:00.000Z",
          }),
          activity({
            id: "strava-lift",
            providerSlug: "strava",
            sport: "strength",
            startTime: "2026-03-04T18:00:00.000Z",
          }),
        ],
      })
    );

    expect(week.summary.lifting.count).toBe(2);
    expect(week.summary.cardio.count).toBe(1);
    expect(week.days[2]?.lifting.workouts.map((item) => item.id)).toEqual([
      "manual-legs",
    ]);
    expect(week.days[2]?.cardio.activities.map((item) => item.id)).toEqual([
      "strava-lift",
    ]);
  });
});

describe("date bucketing", () => {
  it("buckets an activity onto the viewer local date, not the UTC date", () => {
    const late = activity({
      id: "late",
      startTime: "2026-03-02T03:30:00.000Z",
      title: "Late run",
    });
    const week = assembleTrainingWeek(
      weekInput({
        weekStart: "2026-02-23",
        activities: [late],
        cycles: [
          cycle(viewer, "2026-03-01", "2026-03-01T12:00:00.000Z", 61, 8),
        ],
      })
    );
    const sunday = week.days.find((day) => day.date === "2026-03-01");
    expect(week.days.map((day) => day.date)).toEqual([
      "2026-02-23",
      "2026-02-24",
      "2026-02-25",
      "2026-02-26",
      "2026-02-27",
      "2026-02-28",
      "2026-03-01",
    ]);
    expect(sunday?.cardio.activities.map((item) => item.id)).toEqual(["late"]);
    expect(sunday?.whoop.signal).toEqual({
      recoveryScore: 61,
      strain: 8,
      stepCount: null,
      ...quietWhoop,
    });
    expect(
      week.days
        .filter((day) => day.date !== "2026-03-01")
        .every((day) => day.cardio.activities.length === 0)
    ).toBe(true);
  });

  it("starts the week on Monday and clamps future weeks to the current week", () => {
    const now = new Date("2026-03-04T15:00:00.000Z");
    expect(weekStartMonday(now, "UTC")).toBe(monday);
    expect(weekStartMonday(new Date("2026-03-08T23:00:00.000Z"), "UTC")).toBe(
      monday
    );
    expect(
      weekStartMonday(new Date("2026-03-01T15:00:00.000Z"), "Asia/Tokyo")
    ).toBe(monday);
    expect(
      weekStartMonday(new Date("2026-03-01T14:00:00.000Z"), "Asia/Tokyo")
    ).toBe("2026-02-23");

    const future = clampWeekStart("2026-03-18", now, "UTC");
    expect(future.weekStart).toBe(monday);
    expect(future.isCurrentWeek).toBe(true);
    expect(future.canGoNext).toBe(false);
    expect(future.nextWeek).toBeNull();

    const previous = clampWeekStart("2026-02-18", now, "UTC");
    expect(previous.weekStart).toBe("2026-02-16");
    expect(previous.canGoNext).toBe(true);
    expect(previous.nextWeek).toBe("2026-02-23");
  });

  it("counts cardio and lifting separately and averages recovery across scored days", () => {
    const week = assembleTrainingWeek(
      weekInput({
        activities: [
          activity({ id: "run", title: "Easy", sport: "run" }),
          activity({
            id: "manual-ride",
            providerSlug: null,
            sport: "ride",
            title: "Commute",
            startTime: "2026-03-03T15:00:00.000Z",
          }),
          activity({
            id: "lift",
            providerSlug: "hevy",
            sport: "strength",
            title: "Push",
            startTime: "2026-03-03T23:30:00.000Z",
            setCount: 12,
            exerciseCount: 4,
            volumeKg: 4000,
          }),
          activity({
            id: "manual-strength",
            providerSlug: null,
            sport: "strength",
            title: "Notes",
            startTime: "2026-03-04T15:00:00.000Z",
          }),
          activity({
            id: "next-week",
            startTime: "2026-03-09T15:00:00.000Z",
          }),
          activity({
            id: "someone-else",
            userId: other,
            startTime: "2026-03-02T16:00:00.000Z",
          }),
        ],
        cycles: [
          cycle(viewer, monday, "2026-03-02T10:00:00.000Z", 72, "14.2", 8234),
          cycle(viewer, "2026-03-03", "2026-03-03T10:00:00.000Z", null, 8),
          cycle(viewer, "2026-03-04", "2026-03-04T10:00:00.000Z", 80, 10),
          cycle(other, "2026-03-05", "2026-03-05T10:00:00.000Z", 99, 20),
        ],
      })
    );

    expect(week.summary.cardio).toEqual({
      connection: "connected",
      count: 2,
      kind: "sessions",
    });
    expect(week.summary.lifting).toEqual({
      connection: "connected",
      count: 2,
      kind: "sessions",
    });
    expect(week.summary.recovery.average).toBe(76);
    expect(week.days[0]?.whoop.signal).toEqual({
      recoveryScore: 72,
      strain: 14.2,
      stepCount: 8234,
      ...quietWhoop,
    });
    expect(week.days[1]?.whoop.signal).toEqual({
      recoveryScore: null,
      strain: 8,
      stepCount: null,
      ...quietWhoop,
    });
    expect(week.days[1]?.lifting.workouts).toEqual([
      {
        id: "lift",
        title: "Push",
        setCount: 12,
        exerciseCount: 4,
        volumeKg: 4000,
      },
    ]);
    expect(week.days[3]?.whoop.signal).toBeNull();
    expect(
      week.days.some((day) =>
        day.cardio.activities.some((item) => item.id === "next-week")
      )
    ).toBe(false);
    expect(
      week.days.some((day) =>
        day.cardio.activities.some((item) => item.id === "manual-strength")
      )
    ).toBe(false);
    expect(week.days[2]?.lifting.workouts.map((item) => item.id)).toEqual([
      "manual-strength",
    ]);
  });
});

describe("nutrition week summary", () => {
  it("averages logged days and keeps fasting at zero", () => {
    const week = assembleTrainingWeek(
      weekInput({
        nutrition: {
          configured: true,
          targetCaloriesKcal: 2200,
          targetProteinG: 160,
          days: [
            {
              date: "2026-03-02",
              caloriesKcal: 2100,
              proteinG: 140,
              status: "normal",
            },
            {
              date: "2026-03-03",
              caloriesKcal: 1800,
              proteinG: 100,
              status: "fasting",
            },
            {
              date: "2026-03-04",
              caloriesKcal: 2500,
              proteinG: 160,
              status: "incomplete",
            },
          ],
        },
      })
    );
    expect(week.summary.nutrition).toEqual({
      configured: true,
      averageCaloriesKcal: 1050,
      targetCaloriesKcal: 2200,
      targetProteinG: 160,
    });
    expect(week.days[0]?.nutrition).toMatchObject({
      caloriesKcal: 2100,
      logged: true,
      status: "normal",
    });
    expect(week.days[1]?.nutrition?.status).toBe("fasting");
    expect(week.days[2]?.nutrition?.logged).toBe(true);
    expect(week.days[3]?.nutrition).toMatchObject({
      caloriesKcal: 0,
      logged: false,
    });
  });
});

describe("tasks week summary", () => {
  it("counts done and open tasks per day and for the week", () => {
    const week = assembleTrainingWeek(
      weekInput({
        tasks: [
          { date: "2026-03-02", completed: 2, open: 0 },
          { date: "2026-03-04", completed: 1, open: 2 },
          { date: "2026-03-04", completed: 1, open: 0 },
          { date: "2026-03-08", completed: 0, open: 1 },
          { date: "2026-03-09", completed: 5, open: 5 },
        ],
      })
    );
    expect(week.summary.tasks).toEqual({ completed: 4, open: 3 });
    expect(week.days[0]?.tasks).toEqual({ completed: 2, open: 0 });
    expect(week.days[1]?.tasks).toEqual({ completed: 0, open: 0 });
    expect(week.days[2]?.tasks).toEqual({ completed: 2, open: 2 });
    expect(week.days[6]?.tasks).toEqual({ completed: 0, open: 1 });
  });

  it("reads zero when no tasks are given", () => {
    const week = assembleTrainingWeek(weekInput({}));
    expect(week.summary.tasks).toEqual({ completed: 0, open: 0 });
    expect(week.days.every((day) => day.tasks.open === 0)).toBe(true);
  });
});

describe("today in the viewer's time zone", () => {
  it("uses the local calendar day, not UTC", () => {
    // 02:30 UTC is still Dec 16 in New York and already Dec 17 in Tokyo.
    const now = new Date("2026-12-17T02:30:00.000Z");
    const lateNight = activity({
      id: "late-night",
      sport: "run",
      startTime: "2026-12-17T01:00:00.000Z",
      distanceM: 5000,
    });
    const nextMorning = activity({
      id: "next-morning",
      sport: "ride",
      startTime: "2026-12-17T06:00:00.000Z",
      distanceM: 12_000,
    });
    const input = {
      weekStart: null,
      now,
      activities: [lateNight, nextMorning],
    };

    const newYork = assembleTrainingWeek(
      weekInput({ ...input, timeZone: "America/New_York" })
    );
    expect(newYork.today).toBe("2026-12-16");
    expect(newYork.days.map((day) => day.date)).toEqual([
      "2026-12-13",
      "2026-12-14",
      "2026-12-15",
      "2026-12-16",
      "2026-12-17",
      "2026-12-18",
      "2026-12-19",
    ]);
    expect(newYork.days[3]?.isToday).toBe(true);
    expect(
      newYork.days
        .find((day) => day.isToday)
        ?.cardio.activities.map((item) => item.id)
    ).toEqual(["late-night"]);

    const tokyo = assembleTrainingWeek(
      weekInput({ ...input, timeZone: "Asia/Tokyo" })
    );
    expect(tokyo.today).toBe("2026-12-17");
    expect(tokyo.days.map((day) => day.date)).toEqual([
      "2026-12-14",
      "2026-12-15",
      "2026-12-16",
      "2026-12-17",
      "2026-12-18",
      "2026-12-19",
      "2026-12-20",
    ]);
    expect(tokyo.days[3]?.isToday).toBe(true);
    expect(
      tokyo.days
        .find((day) => day.isToday)
        ?.cardio.activities.map((item) => item.id)
    ).toEqual(["late-night", "next-morning"]);
  });
});

describe("dashboard default day window", () => {
  it.each([
    ["Monday", "2026-12-21", "2026-12-18", "2026-12-24"],
    ["Tuesday", "2026-12-22", "2026-12-19", "2026-12-25"],
    ["Wednesday", "2026-12-23", "2026-12-20", "2026-12-26"],
    ["Thursday", "2026-12-24", "2026-12-21", "2026-12-27"],
    ["Friday", "2026-12-25", "2026-12-21", "2026-12-27"],
    ["Saturday", "2026-12-26", "2026-12-21", "2026-12-27"],
    ["Sunday", "2026-12-27", "2026-12-21", "2026-12-27"],
  ] as const)(
    "puts %s in the 4th column or later",
    (_weekday, today, start, end) => {
      expect(dashboardDefaultWeekStart(today)).toBe(start);
      const bounds = resolveTrainingWeekBounds(
        null,
        new Date(`${today}T15:00:00.000Z`),
        "UTC"
      );
      expect(bounds.weekStart).toBe(start);
      expect(bounds.weekEnd).toBe(end);
      expect(bounds.isCurrentWeek).toBe(true);
      expect(bounds.previousWeek).toBe("2026-12-14");
      expect(bounds.nextWeek).toBeNull();
      const dates = weekDates(bounds.weekStart);
      expect(dates).toHaveLength(7);
      expect(dates[0]).toBe(start);
      expect(dates[6]).toBe(end);
      expect(dates.indexOf(today)).toBeGreaterThanOrEqual(3);
    }
  );

  it("slides across a year boundary", () => {
    expect(dashboardDefaultWeekStart("2027-01-04")).toBe("2027-01-01");
    expect(weekDates("2027-01-01")).toEqual([
      "2027-01-01",
      "2027-01-02",
      "2027-01-03",
      "2027-01-04",
      "2027-01-05",
      "2027-01-06",
      "2027-01-07",
    ]);
    const monday = resolveTrainingWeekBounds(
      null,
      new Date("2027-01-04T15:00:00.000Z"),
      "UTC"
    );
    expect(monday.weekStart).toBe("2027-01-01");
    expect(monday.previousWeek).toBe("2026-12-28");

    expect(dashboardDefaultWeekStart("2027-01-01")).toBe("2026-12-28");
    const friday = resolveTrainingWeekBounds(
      null,
      new Date("2027-01-01T15:00:00.000Z"),
      "UTC"
    );
    expect(friday.weekStart).toBe("2026-12-28");
    expect(friday.weekEnd).toBe("2027-01-03");
    expect(weekDates(friday.weekStart).indexOf("2027-01-01")).toBe(4);
  });

  it("keeps seven calendar days across a daylight-saving change", () => {
    // US clocks spring forward on Sunday 2026-03-08. Monday 2026-03-09
    // slides the default row back to Friday 2026-03-06.
    const bounds = resolveTrainingWeekBounds(
      null,
      new Date("2026-03-09T16:00:00.000Z"),
      "America/New_York"
    );
    expect(bounds.weekStart).toBe("2026-03-06");
    expect(bounds.weekEnd).toBe("2026-03-12");
    expect(weekDates(bounds.weekStart)).toEqual([
      "2026-03-06",
      "2026-03-07",
      "2026-03-08",
      "2026-03-09",
      "2026-03-10",
      "2026-03-11",
      "2026-03-12",
    ]);
    const range = trainingWeekQueryRange(bounds.weekStart);
    expect(range.queryStart <= bounds.weekStart).toBe(true);
    expect(range.queryEnd > bounds.weekEnd).toBe(true);
  });

  it("uses the account local day when it differs from UTC", () => {
    // 02:30 UTC on Dec 17 is still Wednesday Dec 16 in New York.
    const now = new Date("2026-12-17T02:30:00.000Z");
    const newYork = resolveTrainingWeekBounds(null, now, "America/New_York");
    expect(newYork.weekStart).toBe("2026-12-13");
    expect(newYork.weekEnd).toBe("2026-12-19");
    expect(weekDates(newYork.weekStart)[3]).toBe("2026-12-16");

    const tokyo = resolveTrainingWeekBounds(null, now, "Asia/Tokyo");
    expect(tokyo.weekStart).toBe("2026-12-14");
    expect(tokyo.weekEnd).toBe("2026-12-20");
    expect(weekDates(tokyo.weekStart)[3]).toBe("2026-12-17");
  });

  it("keeps a requested past week on Monday to Sunday", () => {
    const now = new Date("2026-12-21T15:00:00.000Z");
    const past = resolveTrainingWeekBounds("2026-12-14", now, "UTC");
    expect(past.weekStart).toBe("2026-12-14");
    expect(past.weekEnd).toBe("2026-12-20");
    expect(past.isCurrentWeek).toBe(false);
    expect(past.previousWeek).toBe("2026-12-07");
    expect(past.nextWeek).toBe("2026-12-21");
    expect(clampWeekStart(null, now, "UTC").weekStart).toBe("2026-12-21");
  });

  it.each([
    ["Monday", "2026-12-21", "2026-12-23"],
    ["Wednesday", "2026-12-23", "2026-12-24"],
    ["Thursday", "2026-12-24", "2026-12-23"],
  ] as const)(
    "treats a current-week date like the default row on a %s",
    (_weekday, today, midweek) => {
      const now = new Date(`${today}T15:00:00.000Z`);
      const fallback = resolveTrainingWeekBounds(null, now, "UTC");
      expect(resolveTrainingWeekBounds("2026-12-21", now, "UTC")).toEqual(
        fallback
      );
      expect(resolveTrainingWeekBounds(midweek, now, "UTC")).toEqual(fallback);
      expect(resolveTrainingWeekBounds("2026-12-28", now, "UTC")).toEqual(
        fallback
      );
      expect(resolveTrainingWeekBounds("2027-01-04", now, "UTC")).toEqual(
        fallback
      );
    }
  );

  it("pads the loader query so a slid row is fully covered", () => {
    for (const start of [
      "2026-12-18",
      "2027-01-01",
      "2026-12-28",
      "2026-03-06",
    ]) {
      const end = weekDates(start)[6] ?? start;
      const range = trainingWeekQueryRange(start);
      expect(range.queryStart < start).toBe(true);
      expect(range.queryEnd > end).toBe(true);
    }
  });
});

describe("slid default row totals", () => {
  it("counts a Friday workout and calories and ignores the Thursday before", () => {
    const week = assembleTrainingWeek(
      weekInput({
        weekStart: null,
        timeZone: "UTC",
        now: new Date("2026-12-21T15:00:00.000Z"),
        activities: [
          activity({
            id: "friday-run",
            startTime: "2026-12-18T15:00:00.000Z",
            title: "Friday run",
          }),
          activity({
            id: "thursday-run",
            startTime: "2026-12-17T15:00:00.000Z",
            title: "Thursday run",
          }),
          activity({
            id: "monday-lift",
            providerSlug: "hevy",
            sport: "strength",
            startTime: "2026-12-21T15:00:00.000Z",
            distanceM: null,
            setCount: 8,
            exerciseCount: 3,
            volumeKg: 2000,
          }),
        ],
        nutrition: {
          configured: true,
          targetCaloriesKcal: 2200,
          days: [
            {
              date: "2026-12-17",
              caloriesKcal: 1800,
              proteinG: 100,
              status: "normal",
            },
            {
              date: "2026-12-18",
              caloriesKcal: 2400,
              proteinG: 150,
              status: "normal",
            },
            {
              date: "2026-12-21",
              caloriesKcal: 2000,
              proteinG: 140,
              status: "normal",
            },
          ],
        },
        tasks: [
          { date: "2026-12-17", completed: 4, open: 0 },
          { date: "2026-12-18", completed: 1, open: 1 },
          { date: "2026-12-21", completed: 2, open: 0 },
        ],
      })
    );

    expect(week.today).toBe("2026-12-21");
    expect(week.weekStart).toBe("2026-12-18");
    expect(week.weekEnd).toBe("2026-12-24");
    expect(week.isCurrentWeek).toBe(true);
    expect(week.previousWeek).toBe("2026-12-14");
    expect(week.days.map((day) => day.date)).toEqual([
      "2026-12-18",
      "2026-12-19",
      "2026-12-20",
      "2026-12-21",
      "2026-12-22",
      "2026-12-23",
      "2026-12-24",
    ]);
    expect(week.days[0]?.cardio.activities.map((item) => item.id)).toEqual([
      "friday-run",
    ]);
    expect(week.days[0]?.nutrition).toMatchObject({
      caloriesKcal: 2400,
      logged: true,
    });
    expect(week.days[0]?.tasks).toEqual({ completed: 1, open: 1 });
    expect(
      week.days.some((day) =>
        day.cardio.activities.some((item) => item.id === "thursday-run")
      )
    ).toBe(false);
    expect(week.summary.cardio.count).toBe(1);
    expect(week.summary.lifting.count).toBe(1);
    expect(week.summary.nutrition.averageCaloriesKcal).toBe(2200);
    expect(week.summary.tasks).toEqual({ completed: 3, open: 1 });
    expect(week.days.find((day) => day.isToday)?.date).toBe("2026-12-21");
  });
});

describe("training week input", () => {
  it("accepts a calendar week and drops an unsafe timezone", () => {
    expect(parseWeekField("2026-03-02")).toBe("2026-03-02");
    expect(parseWeekField(null)).toBeNull();
    expect(parseWeekField("")).toBeNull();
    expect(() => parseWeekField("2026-02-31")).toThrow(ValidationError);
    expect(() => parseWeekField("2026-03-02'; drop table")).toThrow(
      ValidationError
    );
    expect(parseRequestedTimeZone("America/New_York")).toBe("America/New_York");
    expect(parseRequestedTimeZone("America/New_York'; drop table")).toBeNull();
  });
});

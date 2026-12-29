import type {
  TrainingWeek,
  TrainingWeekDay,
} from "@/lib/training-week/assemble";

/** Friday of the sample week, so the grid includes a rest day, today, and future days. */
export const FIXTURE_TODAY = "2026-12-11";
export const FIXTURE_WEEK_START = "2026-12-07";

function day(
  date: string,
  overrides: Partial<TrainingWeekDay> = {}
): TrainingWeekDay {
  return {
    date,
    isToday: date === FIXTURE_TODAY,
    tasks: { completed: 0, open: 0 },
    nutrition: null,
    whoop: { connection: "connected", signal: null },
    cardio: { connection: "connected", activities: [] },
    lifting: { connection: "connected", workouts: [] },
    ...overrides,
  };
}

/**
 * One realistic week for the dashboard grid: workouts, a rest day, a day
 * with no Whoop or food, today, and two future days.
 */
export function mixedTrainingWeek(): TrainingWeek {
  return {
    timeZone: "America/New_York",
    today: FIXTURE_TODAY,
    weekStart: FIXTURE_WEEK_START,
    weekEnd: "2026-12-13",
    isCurrentWeek: true,
    canGoNext: false,
    previousWeek: "2026-11-30",
    nextWeek: null,
    summary: {
      cardio: { connection: "connected", count: 3, kind: "sessions" },
      lifting: { connection: "connected", count: 2, kind: "sessions" },
      recovery: { connection: "connected", average: 85.5 },
      nutrition: {
        configured: true,
        averageCaloriesKcal: 2323,
        targetCaloriesKcal: 2400,
        targetProteinG: 180,
      },
      tasks: { completed: 4, open: 4 },
    },
    days: [
      day("2026-12-07", {
        lifting: {
          connection: "connected",
          workouts: [
            {
              id: "lift-mon",
              title: "Lower body",
              setCount: 16,
              exerciseCount: 5,
              volumeKg: 14_200,
            },
          ],
        },
        whoop: {
          connection: "connected",
          signal: {
            recoveryScore: 87,
            strain: 13.1,
            stepCount: 9180,
            sleepPerformance: null,
            timeAsleepMin: null,
            caloriesBurnedKcal: null,
          },
        },
        tasks: { completed: 2, open: 0 },
        nutrition: {
          caloriesKcal: 2320,
          proteinG: 160,
          status: "normal",
          logged: true,
        },
      }),
      day("2026-12-08", {
        cardio: {
          connection: "connected",
          activities: [
            {
              id: "run-tue",
              sport: "run",
              title: "Easy run",
              durationSec: 1860,
              distanceM: 8500,
            },
          ],
        },
        lifting: {
          connection: "connected",
          workouts: [
            {
              id: "lift-tue",
              title: "Upper body",
              setCount: 14,
              exerciseCount: 6,
              volumeKg: 12_800,
            },
          ],
        },
        whoop: {
          connection: "connected",
          signal: {
            recoveryScore: 76,
            strain: 16.4,
            stepCount: null,
            sleepPerformance: null,
            timeAsleepMin: null,
            caloriesBurnedKcal: null,
          },
        },
        nutrition: {
          caloriesKcal: 2610,
          proteinG: 170,
          status: "normal",
          logged: true,
        },
      }),
      day("2026-12-09", {
        whoop: {
          connection: "connected",
          signal: {
            recoveryScore: 88,
            strain: null,
            stepCount: 6120,
            sleepPerformance: null,
            timeAsleepMin: null,
            caloriesBurnedKcal: null,
          },
        },
        tasks: { completed: 1, open: 1 },
        nutrition: {
          caloriesKcal: 2110,
          proteinG: 140,
          status: "normal",
          logged: true,
        },
      }),
      day("2026-12-10", {
        cardio: {
          connection: "connected",
          activities: [
            {
              id: "run-thu",
              sport: "run",
              title: "Tempo",
              durationSec: 1500,
              distanceM: 5000,
            },
          ],
        },
      }),
      day("2026-12-11", {
        cardio: {
          connection: "connected",
          activities: [
            {
              id: "ride-fri",
              sport: "ride",
              title: "Evening ride",
              durationSec: 2700,
              distanceM: 16_400,
            },
          ],
        },
        whoop: {
          connection: "connected",
          signal: {
            recoveryScore: 91,
            strain: 12.6,
            stepCount: 10_320,
            sleepPerformance: 86,
            timeAsleepMin: 440,
            caloriesBurnedKcal: 2450,
          },
        },
        tasks: { completed: 1, open: 2 },
        nutrition: {
          caloriesKcal: 2250,
          proteinG: 155,
          status: "normal",
          logged: true,
        },
      }),
      day("2026-12-12", { tasks: { completed: 0, open: 1 } }),
      day("2026-12-13"),
    ],
  };
}

/** Monday 2026-12-21, so the default row is Friday through Thursday. */
export const MONDAY_TODAY = "2026-12-21";
export const MONDAY_SLID_START = "2026-12-18";

function slidDay(
  date: string,
  overrides: Partial<TrainingWeekDay> = {}
): TrainingWeekDay {
  return {
    date,
    isToday: date === MONDAY_TODAY,
    tasks: { completed: 0, open: 0 },
    nutrition: null,
    whoop: { connection: "connected", signal: null },
    cardio: { connection: "connected", activities: [] },
    lifting: { connection: "connected", workouts: [] },
    ...overrides,
  };
}

export function mondaySlidWeek(): TrainingWeek {
  return {
    timeZone: "America/New_York",
    today: MONDAY_TODAY,
    weekStart: MONDAY_SLID_START,
    weekEnd: "2026-12-24",
    isCurrentWeek: true,
    canGoNext: false,
    previousWeek: "2026-12-14",
    nextWeek: null,
    summary: {
      cardio: { connection: "connected", count: 1, kind: "sessions" },
      lifting: { connection: "connected", count: 1, kind: "sessions" },
      recovery: { connection: "connected", average: 80 },
      nutrition: {
        configured: true,
        averageCaloriesKcal: 2200,
        targetCaloriesKcal: 2400,
        targetProteinG: 180,
      },
      tasks: { completed: 3, open: 1 },
    },
    days: [
      slidDay("2026-12-18", {
        cardio: {
          connection: "connected",
          activities: [
            {
              id: "run-fri",
              sport: "run",
              title: "Friday run",
              durationSec: 1800,
              distanceM: 5000,
            },
          ],
        },
        nutrition: {
          caloriesKcal: 2400,
          proteinG: 150,
          status: "normal",
          logged: true,
        },
        tasks: { completed: 1, open: 1 },
      }),
      slidDay("2026-12-19"),
      slidDay("2026-12-20"),
      slidDay("2026-12-21", {
        lifting: {
          connection: "connected",
          workouts: [
            {
              id: "lift-mon",
              title: "Monday lift",
              setCount: 10,
              exerciseCount: 4,
              volumeKg: 8000,
            },
          ],
        },
        nutrition: {
          caloriesKcal: 2000,
          proteinG: 140,
          status: "normal",
          logged: true,
        },
        tasks: { completed: 2, open: 0 },
      }),
      slidDay("2026-12-22"),
      slidDay("2026-12-23"),
      slidDay("2026-12-24"),
    ],
  };
}

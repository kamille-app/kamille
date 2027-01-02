/**
 * Made-up days of the landing page's Sophie, for the previews of habits and
 * the journal. The week of May 12 has the same runs, nights and meals as the
 * landing page. Nothing here comes from a real account.
 */
import { streakFrom, type Streak } from "@/lib/streak/days";
import type { DayRecord } from "@/lib/habits/habits";
import {
  addCalendarDays,
  type TrainingWeek,
  type TrainingWeekDay,
} from "@/lib/training-week/assemble";
import { goalView, type WeeklyGoals } from "@/lib/weekly-goals/weeks";

/** A Saturday, so that most of the week is there. */
export const SAMPLE_TODAY = "2026-05-16";
/** Twelve weeks, starting on a Monday. */
export const SAMPLE_START = "2026-02-23";

export type SampleDay = DayRecord & {
  distanceM: number | null;
  workoutDetail: string | null;
  workoutTime: string | null;
  recovery: number | null;
  book: string | null;
  film: string | null;
  tasksDone: number;
  tasksOpen: number;
};

const EMPTY: SampleDay = {
  sleepMin: null,
  workout: null,
  proteinG: null,
  steps: null,
  pages: null,
  distanceM: null,
  workoutDetail: null,
  workoutTime: null,
  recovery: null,
  book: null,
  film: null,
  tasksDone: 0,
  tasksOpen: 0,
};

const WORKOUTS = [
  { workout: "Run", workoutDetail: "5.4 km · 30 min", distanceM: 5400 },
  { workout: "Upper body", workoutDetail: "45 min", distanceM: null },
  null,
  { workout: "Ride", workoutDetail: "18.2 km · 52 min", distanceM: 18_200 },
  null,
  { workout: "Trail run", workoutDetail: "9.4 km · 58 min", distanceM: 9400 },
  { workout: "Lower body", workoutDetail: "45 min", distanceM: null },
] as const;

/** A number below `size` that jumps about, but is the same for each day. */
const jump = (index: number, seed: number, size: number) =>
  ((((index + seed) * (index + seed + 7) * 7919) % 1009) * 31) % size;

/** An ordinary day some weeks ago. The same day always looks the same. */
function ordinaryDay(index: number): SampleDay {
  // One week without training, and now and then a day.
  const rest = Math.floor(index / 7) === 5 || index % 17 === 3;
  const session = rest ? null : WORKOUTS[index % 7];
  return {
    ...EMPTY,
    ...session,
    workoutTime: session ? "6:10 PM" : null,
    sleepMin: 405 + jump(index, 3, 85),
    proteinG: 100 + jump(index, 11, 34),
    steps: 6200 + jump(index, 23, 6100),
    pages: jump(index, 41, 9) < 2 ? null : 9 + jump(index, 31, 28),
    book: jump(index, 41, 9) < 2 ? null : "Persuasion",
    recovery: 52 + jump(index, 53, 41),
    tasksDone: 2 + (index % 4),
  };
}

const NAMED: Record<string, Partial<SampleDay>> = {
  "2025-05-16": {
    sleepMin: 431,
    workout: "Run",
    workoutDetail: "3.0 km · 21 min",
    workoutTime: "7:05 PM",
    distanceM: 3000,
    proteinG: 92,
    steps: 8120,
    tasksDone: 3,
  },
  "2026-04-16": {
    sleepMin: 446,
    recovery: 71,
    workout: "Trail run",
    workoutDetail: "4.6 km · 38 min",
    workoutTime: "6:10 PM",
    distanceM: 4600,
    proteinG: 112,
    steps: 11_020,
    tasksDone: 3,
  },
  "2026-05-03": {
    sleepMin: 498,
    recovery: 84,
    workout: "Hike",
    workoutDetail: "17.4 km · 5 h",
    workoutTime: "9:40 AM",
    distanceM: 17_400,
    proteinG: 118,
    steps: 27_310,
    tasksDone: 1,
  },
  "2026-05-11": {
    sleepMin: 430,
    recovery: 68,
    proteinG: 116,
    steps: 7340,
    pages: 18,
    book: "Persuasion",
    tasksDone: 5,
  },
  "2026-05-12": {
    sleepMin: 472,
    recovery: 87,
    workout: "Run",
    workoutDetail: "5.2 km · 28 min",
    workoutTime: "8:14 AM",
    distanceM: 5200,
    proteinG: 113,
    steps: 10_480,
    tasksDone: 5,
  },
  "2026-05-13": {
    sleepMin: 470,
    recovery: 74,
    workout: "Upper body",
    workoutDetail: "45 min",
    workoutTime: "6:10 PM",
    proteinG: 122,
    steps: 8210,
    pages: 24,
    book: "Persuasion",
    tasksDone: 4,
  },
  "2026-05-14": {
    sleepMin: 485,
    recovery: 81,
    workout: "Ride",
    workoutDetail: "19.6 km · 55 min",
    workoutTime: "4:30 PM",
    distanceM: 19_600,
    proteinG: 102,
    steps: 6890,
    pages: 12,
    book: "Persuasion",
    tasksDone: 4,
  },
  "2026-05-15": {
    sleepMin: 390,
    recovery: 55,
    proteinG: 114,
    steps: 5120,
    pages: 41,
    book: "Persuasion",
    film: "About Time",
    tasksDone: 3,
  },
  "2026-05-16": {
    sleepMin: 520,
    recovery: 79,
    workout: "Trail run",
    workoutDetail: "10.1 km · 62 min",
    workoutTime: "8:20 AM",
    distanceM: 10_100,
    proteinG: 84,
    steps: 14_260,
    tasksDone: 1,
    tasksOpen: 1,
  },
};

function build(): Map<string, SampleDay> {
  const days = new Map<string, SampleDay>();
  let day = SAMPLE_START;
  for (let index = 0; day < "2026-05-11"; index++) {
    days.set(day, ordinaryDay(index));
    day = addCalendarDays(day, 1);
  }
  for (const [named, part] of Object.entries(NAMED)) {
    days.set(named, { ...EMPTY, ...part });
  }
  return days;
}

export const sampleDays: ReadonlyMap<string, SampleDay> = build();

const CALORIES: Record<string, number> = {
  "2026-05-11": 2080,
  "2026-05-12": 2140,
  "2026-05-13": 2210,
  "2026-05-14": 2050,
  "2026-05-15": 1960,
  "2026-05-16": 1480,
};

function trainingDay(date: string): TrainingWeekDay {
  const sample = sampleDays.get(date) ?? EMPTY;
  const lifting = sample.workout?.endsWith("body") ?? false;
  return {
    date,
    isToday: date === SAMPLE_TODAY,
    tasks: { completed: sample.tasksDone, open: sample.tasksOpen },
    nutrition:
      sample.proteinG === null
        ? null
        : {
            caloriesKcal: CALORIES[date] ?? 2000,
            proteinG: sample.proteinG,
            status: "normal",
            logged: true,
          },
    whoop: {
      connection: "connected",
      signal:
        sample.recovery === null
          ? null
          : {
              recoveryScore: sample.recovery,
              strain: null,
              stepCount: sample.steps,
              sleepPerformance: null,
              timeAsleepMin: sample.sleepMin,
              caloriesBurnedKcal: null,
            },
    },
    cardio: {
      connection: "connected",
      activities:
        sample.workout && !lifting
          ? [
              {
                id: `sample-${date}`,
                sport: sample.workout === "Ride" ? "ride" : "run",
                title: sample.workout,
                durationSec: 3000,
                distanceM: sample.distanceM,
              },
            ]
          : [],
    },
    lifting: {
      connection: "connected",
      workouts: lifting
        ? [
            {
              id: `sample-${date}`,
              title: sample.workout,
              setCount: 14,
              exerciseCount: 5,
              volumeKg: 3400,
            },
          ]
        : [],
    },
  };
}

/** The Dashboard's week for the same days. */
export function sampleTrainingWeek(): TrainingWeek {
  const days = Array.from({ length: 7 }, (_, index) =>
    trainingDay(addCalendarDays("2026-05-11", index))
  );
  return {
    timeZone: "UTC",
    today: SAMPLE_TODAY,
    weekStart: "2026-05-11",
    weekEnd: "2026-05-17",
    isCurrentWeek: true,
    canGoNext: false,
    previousWeek: "2026-05-04",
    nextWeek: null,
    summary: {
      cardio: { connection: "connected", count: 3, kind: "sessions" },
      lifting: { connection: "connected", count: 1, kind: "sessions" },
      recovery: { connection: "connected", average: 74 },
      nutrition: {
        configured: true,
        averageCaloriesKcal: 2088,
        targetCaloriesKcal: 2100,
        targetProteinG: 110,
      },
      tasks: { completed: 22, open: 1 },
    },
    days,
  };
}

export function sampleStreak(): Streak {
  const days = Array.from({ length: 34 }, (_, index) =>
    addCalendarDays(SAMPLE_TODAY, index - 33)
  );
  return streakFrom(days, SAMPLE_TODAY);
}

/** This week's goals as they are today, for the takes that keep them. */
export function sampleGoals(): WeeklyGoals {
  const week = "2026-05-11";
  const view = (target: number, counts: readonly number[]) =>
    goalView({
      on: true,
      week,
      counts: new Map(
        counts.map((count, index) => [
          addCalendarDays(week, -7 * (counts.length - 1 - index)),
          count,
        ])
      ),
      since: addCalendarDays(week, -7 * (counts.length - 1)),
      targetFor: () => target,
      paused: new Set(),
    });
  return {
    week,
    lastWeek: "2026-05-04",
    paused: { thisWeek: false, lastWeek: false },
    goals: {
      food: view(5, [4, 6, 7, 6]),
      workouts: view(3, [2, 4, 4, 4]),
      tasks: {
        ...view(25, [26, 27, 22]),
        source: "kamille",
        notice: null,
        filling: false,
      },
    },
  };
}

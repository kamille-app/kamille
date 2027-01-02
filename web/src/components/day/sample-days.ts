/**
 * Fictional days for `/preview/day`. Sophie's week is the landing page's, so
 * a day here has the same sleep, activity, protein and tasks as there. The
 * two days before it are for the empty and the partly recorded page.
 */
import { type DiaryDay, days } from "@/components/landing/sample-week";
import type { WeekDay } from "@/components/nutrition/types";
import type { DayFood, DayRecord } from "./day-record";

export const SAMPLE_TODAY = "2026-05-15";
/** What the clock says on the sample's today. */
export const SAMPLE_NOW = "14:20";
export const SAMPLE_DAY = "2026-05-12";

const TARGET = { caloriesKcal: 2000, proteinG: 110 };

type Bite = [
  at: string,
  name: string,
  serving: string,
  kcal: number,
  protein: number,
  carbs: number,
  fat: number,
];

function foods(date: string, bites: Bite[]): DayFood[] {
  return bites.map(([at, foodName, servingLabel, kcal, p, c, f], index) => ({
    id: `${date}-food-${index}`,
    loggedHour: Number(at.slice(0, 2)),
    loggedMinute: Number(at.slice(3)),
    foodName,
    servingLabel,
    caloriesKcal: kcal,
    proteinG: p,
    carbsG: c,
    fatG: f,
  }));
}

function drinks(
  water: [at: string, ml: number][],
  drinksMl = 0
): DayRecord["fluid"] {
  const waterMl = water.reduce((total, [, ml]) => total + ml, 0);
  return {
    unit: "ml",
    goalMl: 2000,
    waterMl,
    drinksMl,
    totalMl: waterMl + drinksMl,
    water: water.map(([at, volumeMl], index) => ({
      id: `water-${index}`,
      loggedHour: Number(at.slice(0, 2)),
      loggedMinute: Number(at.slice(3)),
      volumeMl,
    })),
  };
}

function weather(
  date: string,
  high: number,
  low: number,
  weatherCode: number
): DayRecord["weather"] {
  return {
    date,
    temperatureMaxC: high,
    temperatureMinC: low,
    precipitationMm: 0,
    weatherCode,
    kind: "observed",
  };
}

function blank(date: string): DayRecord {
  return {
    date,
    weather: null,
    sleep: null,
    food: [],
    foodStatus: "normal",
    target: TARGET,
    fluid: null,
    workouts: [],
    tasksDone: [],
    tasksOpen: [],
    plays: [],
    books: [],
    watched: [],
    body: [],
  };
}

/** The part of a landing page day that this page shows too. */
function fromWeek(
  date: string,
  wokeAt: string,
  tasks: [at: string, content: string][],
  extra: { strain: number; steps: number }
): { sample: DiaryDay; record: DayRecord } {
  const sample = days.find((day) => day.date === Number(date.slice(8)))!;
  const [hours, mins] = sample.sleep.match(/\d+/g)!.map(Number);
  return {
    sample,
    record: {
      ...blank(date),
      sleep: {
        wokeAt,
        asleepMin: hours! * 60 + mins!,
        recovery: Number.parseInt(sample.recovery, 10),
        ...extra,
      },
      tasksDone: tasks.map(([at, content], index) => ({
        id: `${date}-task-${index}`,
        content,
        at,
      })),
      tasksOpen: sample.taskDone
        ? []
        : [{ id: `${date}-task-open`, content: sample.task }],
    },
  };
}

function plays(artist: string, times: string[]): DayRecord["plays"] {
  return times.map((at) => ({ artist, at }));
}

function tuesday(): DayRecord {
  const { sample, record } = fromWeek(
    "2026-05-12",
    "06:58",
    [
      ["09:35", "Reply to the landlord"],
      ["10:20", "Book the dentist"],
      ["11:50", "Send the invoice"],
      ["17:20", "Water the plants"],
      ["21:05", "Lay out the gym clothes"],
    ],
    { strain: 12.4, steps: 11_420 }
  );
  return {
    ...record,
    weather: weather(record.date, 19, 9, 2),
    food: foods(record.date, [
      ["07:20", "Banana", "1 medium", 105, 1, 27, 0],
      ["09:10", "Porridge with blueberries", "1 bowl", 340, 12, 58, 7],
      ["09:15", "Coffee with milk", "1 mug", 40, 3, 4, 2],
      ["12:45", "Chicken and rice", "1 plate", 610, 46, 71, 16],
      ["16:05", "Yogurt with honey", "1 bowl", 220, 18, 25, 5],
      ["19:30", "Salmon with potatoes", "1 plate", 530, 33, 42, 26],
    ]),
    fluid: drinks(
      [
        ["07:05", 250],
        ["08:50", 500],
        ["12:50", 250],
        ["16:10", 250],
        ["19:35", 250],
      ],
      240
    ),
    workouts: [
      {
        id: "sample-run",
        title: sample.activity.title,
        sport: "run",
        at: "08:14",
        durationSec: 28 * 60,
        distanceM: 5200,
        setCount: 0,
      },
    ],
    plays: [
      ...plays(sample.artist, [
        "08:42",
        "08:46",
        "08:50",
        "08:53",
        "08:57",
        "09:02",
      ]),
      ...plays(sample.artist, ["21:20", "21:24", "21:29"]),
    ],
    books: [{ id: "sample-book", title: "Walden", event: "started" }],
    body: [{ name: "Weight", value: 64.5, unit: "kg" }],
  };
}

function wednesday(): DayRecord {
  const { sample, record } = fromWeek(
    "2026-05-13",
    "07:10",
    [
      ["10:05", "Renew the train pass"],
      ["13:30", "Call the bike shop"],
      ["20:40", "Sort the laundry"],
    ],
    { strain: 11.2, steps: 8210 }
  );
  return {
    ...record,
    weather: weather(record.date, 16, 8, 61),
    food: foods(record.date, [
      ["07:45", "Eggs on toast", "2 slices", 390, 24, 31, 18],
      ["12:30", "Lentil soup with bread", "1 bowl", 520, 27, 74, 11],
      ["17:15", "Yogurt with honey", "1 bowl", 220, 18, 25, 5],
      ["19:50", "Turkey chili", "1 bowl", 610, 53, 58, 17],
    ]),
    fluid: drinks([
      ["07:50", 250],
      ["12:35", 500],
      ["18:20", 750],
    ]),
    workouts: [
      {
        id: "sample-upper",
        title: sample.activity.title,
        sport: "strength",
        at: "18:10",
        durationSec: 45 * 60,
        distanceM: null,
        setCount: 14,
      },
    ],
    plays: plays(sample.artist, ["17:42", "17:46", "17:52", "17:57"]),
  };
}

function thursday(): DayRecord {
  const { sample, record } = fromWeek(
    "2026-05-14",
    "07:02",
    [
      ["09:20", "Pay the water bill"],
      ["11:15", "Pick up the parcel"],
      ["15:50", days[2]!.task],
      ["20:15", "Write to Mara"],
    ],
    { strain: 13.8, steps: 6940 }
  );
  return {
    ...record,
    weather: weather(record.date, 21, 10, 0),
    food: foods(record.date, [
      ["08:05", "Porridge with blueberries", "1 bowl", 340, 12, 58, 7],
      ["13:00", "Chicken and rice", "1 plate", 610, 46, 71, 16],
      ["19:20", "Lemon orzo with salmon", "1 serving", 640, 44, 68, 21],
    ]),
    fluid: drinks([
      ["08:10", 250],
      ["13:05", 500],
      ["17:30", 750],
    ]),
    workouts: [
      {
        id: "sample-ride",
        title: sample.activity.title,
        sport: "ride",
        at: "16:30",
        durationSec: 55 * 60,
        distanceM: 19_600,
        setCount: 0,
      },
    ],
    plays: plays(sample.artist, ["17:35", "17:40", "17:44"]),
    watched: [
      {
        id: "sample-film",
        title: "The General",
        year: 1926,
        rating: 4,
        rewatch: true,
      },
    ],
  };
}

/** Friday, at `SAMPLE_NOW`. */
function friday(): DayRecord {
  const { sample, record } = fromWeek(
    "2026-05-15",
    "07:40",
    [
      ["11:05", "Answer the survey"],
      ["13:40", "Order cat food"],
    ],
    { strain: 4.1, steps: 3120 }
  );
  return {
    ...record,
    weather: { ...weather(record.date, 18, 11, 3)!, kind: "forecast" },
    food: foods(record.date, [
      ["08:30", "Eggs on toast", "2 slices", 390, 24, 31, 18],
      ["12:55", "Lentil soup with bread", "1 bowl", 520, 27, 74, 11],
    ]),
    fluid: drinks([
      ["08:35", 250],
      ["13:00", 500],
    ]),
    plays: plays(sample.artist, ["08:31", "08:35", "08:39", "08:44"]),
    books: [{ id: "sample-finished", title: "Walden", event: "finished" }],
  };
}

/** The food log was given up after breakfast, and no watch was worn. */
function sunday(): DayRecord {
  return {
    ...blank("2026-05-10"),
    food: foods("2026-05-10", [
      ["09:40", "Pancakes", "3 pieces", 480, 13, 66, 18],
    ]),
    foodStatus: "incomplete",
    tasksDone: [{ id: "sunday-task", content: "Call home", at: "18:05" }],
  };
}

const RECORDS = new Map(
  [sunday(), tuesday(), wednesday(), thursday(), friday()].map((day) => [
    day.date,
    day,
  ])
);

export function sampleDay(date: string): DayRecord {
  return RECORDS.get(date) ?? blank(date);
}

/** Calories for the week strip's rings. */
export const SAMPLE_WEEK_FOOD: WeekDay[] = [...RECORDS.values()].map((day) => ({
  date: day.date,
  caloriesKcal: day.food.reduce((sum, food) => sum + food.caloriesKcal, 0),
  targets: { ...TARGET, carbsG: 230, fatG: 65, fiberG: 25 },
}));

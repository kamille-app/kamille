/**
 * One day of one person's own entries, and how the day page reads it. Times
 * are HH:MM on that day in the person's time zone. Whatever builds a
 * `DayRecord` converts instants first, so nothing in here needs a zone.
 */
import type { FluidDay, LogEntry } from "@/components/nutrition/types";
import type { DistanceUnit } from "@/lib/fitness/distance";
import { formatDistance } from "@/lib/fitness/distance";
import type { NutritionDayStatus } from "@/lib/training-week/assemble";
import type { WeatherDay } from "@/lib/weather/client";

export type DaySleep = {
  /** Null once the night is too old for its times to be sent. */
  wokeAt: string | null;
  asleepMin: number | null;
  recovery: number | null;
  strain: number | null;
  steps: number | null;
};

export type DayFood = Pick<
  LogEntry,
  | "id"
  | "loggedHour"
  | "loggedMinute"
  | "foodName"
  | "servingLabel"
  | "caloriesKcal"
  | "proteinG"
  | "carbsG"
  | "fatG"
>;

export type DayWorkout = {
  id: string;
  title: string;
  /** "run", "ride", "walk", "hike", "strength" and so on. */
  sport: string;
  at: string;
  durationSec: number | null;
  distanceM: number | null;
  setCount: number;
};

export type DayTask = { id: string; content: string; at: string };

export type DayPlay = { artist: string; at: string };

/** Nothing in here has a time of day, only a date. */
export type DayUndated = {
  books: { id: string; title: string; event: "started" | "finished" }[];
  watched: {
    id: string;
    title: string;
    year: number | null;
    rating: number | null;
    rewatch: boolean;
  }[];
  body: { name: string; value: number; unit: string }[];
};

export type DayRecord = DayUndated & {
  date: string;
  weather: WeatherDay | null;
  sleep: DaySleep | null;
  food: DayFood[];
  foodStatus: NutritionDayStatus;
  target: { caloriesKcal: number; proteinG: number } | null;
  fluid: FluidDay | null;
  workouts: DayWorkout[];
  tasksDone: DayTask[];
  /** Due that day and not done. */
  tasksOpen: { id: string; content: string }[];
  plays: DayPlay[];
};

export type DayMoment =
  | { kind: "woke"; at: string; sleep: DaySleep }
  | { kind: "workout"; at: string; workout: DayWorkout }
  | { kind: "meal"; at: string; foods: DayFood[]; waterMl: number }
  | { kind: "water"; at: string; ml: number }
  | { kind: "tasks"; at: string; tasks: DayTask[] }
  | { kind: "music"; at: string; until: string; artist: string; songs: number };

export type DayPart = "Night" | "Morning" | "Afternoon" | "Evening";

export type DayRow =
  | { kind: "moment"; moment: DayMoment }
  /** At least `QUIET_MIN` minutes without an entry. */
  | { kind: "quiet"; until: string };

/** A gap this long says so. A shorter one is only ordinary space. */
const QUIET_MIN = 180;
/** Songs further apart than this are two times of listening. */
const SAME_LISTENING_MIN = 30;
/** Water this close to a meal was drunk with it. */
const WITH_MEAL_MIN = 15;

export function minutes(at: string): number {
  return Number(at.slice(0, 2)) * 60 + Number(at.slice(3, 5));
}

export function clock(hour: number, minute: number): string {
  return `${String(hour).padStart(2, "0")}:${String(minute).padStart(2, "0")}`;
}

function sum<T>(items: readonly T[], value: (item: T) => number): number {
  return items.reduce((total, item) => total + value(item), 0);
}

export function foodTotals(foods: readonly DayFood[]) {
  return {
    caloriesKcal: sum(foods, (food) => food.caloriesKcal),
    proteinG: sum(foods, (food) => food.proteinG),
    carbsG: sum(foods, (food) => food.carbsG),
    fatG: sum(foods, (food) => food.fatG),
  };
}

/**
 * Foods of one hour are one meal, as in the food log. Water logged around a
 * meal belongs to it, also when it falls in the next hour.
 */
function eating(day: DayRecord): DayMoment[] {
  const meals = new Map<number, Extract<DayMoment, { kind: "meal" }>>();
  for (const food of day.food) {
    const at = clock(food.loggedHour, food.loggedMinute);
    const meal = meals.get(food.loggedHour);
    if (meal) {
      meal.foods = [...meal.foods, food];
      meal.at = minutes(at) < minutes(meal.at) ? at : meal.at;
    } else {
      const foods = [food];
      meals.set(food.loggedHour, { kind: "meal", at, foods, waterMl: 0 });
    }
  }
  const alone: DayMoment[] = [];
  for (const { loggedHour, loggedMinute, volumeMl } of day.fluid?.water ?? []) {
    const at = clock(loggedHour, loggedMinute);
    const away = (meal: DayMoment) => Math.abs(minutes(meal.at) - minutes(at));
    const nearest = [...meals.values()].sort((x, y) => away(x) - away(y))[0];
    if (nearest && away(nearest) <= WITH_MEAL_MIN) {
      nearest.waterMl += volumeMl;
    } else {
      alone.push({ kind: "water", at, ml: volumeMl });
    }
  }
  return [...meals.values(), ...alone];
}

/** One entry for each time of listening, named after who was heard most. */
export function listening(
  plays: readonly DayPlay[]
): Extract<DayMoment, { kind: "music" }>[] {
  const sorted = [...plays].sort((a, b) => minutes(a.at) - minutes(b.at));
  const groups: DayPlay[][] = [];
  for (const play of sorted) {
    const group = groups.at(-1);
    const last = group?.at(-1);
    if (last && minutes(play.at) - minutes(last.at) <= SAME_LISTENING_MIN) {
      group!.push(play);
    } else {
      groups.push([play]);
    }
  }
  return groups.map((group) => {
    const counts = new Map<string, number>();
    for (const { artist } of group) {
      counts.set(artist, (counts.get(artist) ?? 0) + 1);
    }
    const [artist] = [...counts].sort((a, b) => b[1] - a[1])[0]!;
    return {
      kind: "music",
      at: group[0]!.at,
      until: group.at(-1)!.at,
      artist,
      songs: group.length,
    };
  });
}

/** Everything with a time, in order. Tasks done in a row are one moment. */
export function dayMoments(day: DayRecord): DayMoment[] {
  const all: DayMoment[] = [
    ...(day.sleep?.wokeAt
      ? [{ kind: "woke" as const, at: day.sleep.wokeAt, sleep: day.sleep }]
      : []),
    ...eating(day),
    ...day.workouts.map((workout): DayMoment => ({
      kind: "workout",
      at: workout.at,
      workout,
    })),
    ...day.tasksDone.map((task): DayMoment => ({
      kind: "tasks",
      at: task.at,
      tasks: [task],
    })),
    ...listening(day.plays),
  ].sort((a, b) => minutes(a.at) - minutes(b.at));
  const moments: DayMoment[] = [];
  for (const moment of all) {
    const last = moments.at(-1);
    if (
      moment.kind === "tasks" &&
      last?.kind === "tasks" &&
      dayPart(last.at) === dayPart(moment.at)
    ) {
      last.tasks = [...last.tasks, ...moment.tasks];
    } else {
      moments.push({ ...moment });
    }
  }
  return moments;
}

export function dayPart(at: string): DayPart {
  const hour = Number(at.slice(0, 2));
  if (hour < 5) return "Night";
  if (hour < 12) return "Morning";
  return hour < 18 ? "Afternoon" : "Evening";
}

function endOf(moment: DayMoment): number {
  switch (moment.kind) {
    case "workout":
      return (
        minutes(moment.at) + Math.round((moment.workout.durationSec ?? 0) / 60)
      );
    case "music":
      return minutes(moment.until);
    case "tasks":
      return minutes(moment.tasks.at(-1)!.at);
    default:
      return minutes(moment.at);
  }
}

/** The moments under their part of the day, with the long gaps between. */
export function dayParts(
  moments: readonly DayMoment[]
): { part: DayPart; rows: DayRow[] }[] {
  const parts: { part: DayPart; rows: DayRow[] }[] = [];
  let end: number | null = null;
  for (const moment of moments) {
    const quiet = end !== null && minutes(moment.at) - end >= QUIET_MIN;
    if (quiet) {
      // Under the part it starts in, so a heading is never followed by it.
      parts.at(-1)!.rows.push({ kind: "quiet", until: moment.at });
    }
    const part = dayPart(moment.at);
    if (parts.at(-1)?.part !== part) {
      parts.push({ part, rows: [] });
    }
    parts.at(-1)!.rows.push({ kind: "moment", moment });
    end = Math.max(end ?? 0, endOf(moment));
  }
  return parts;
}

export function dayIsEmpty(day: DayRecord): boolean {
  return (
    dayMoments(day).length === 0 &&
    day.sleep === null &&
    day.tasksOpen.length === 0 &&
    day.books.length + day.watched.length + day.body.length === 0
  );
}

export function durationText(totalMin: number): string {
  const hours = Math.floor(totalMin / 60);
  const rest = Math.round(totalMin % 60);
  if (hours === 0) return `${rest} min`;
  return rest === 0
    ? `${hours}h`
    : `${hours}h ${String(rest).padStart(2, "0")}m`;
}

const VERBS: Record<string, string> = {
  run: "ran",
  ride: "rode",
  walk: "walked",
  hike: "hiked",
};

/**
 * One plain sentence from what is recorded: the longest workout, or else
 * the night, and the tasks. It never guesses, so it can be missing.
 */
export function dayStory(
  day: DayRecord,
  distanceUnit: DistanceUnit
): string | null {
  const facts: string[] = [];
  const workout = [...day.workouts].sort(
    (a, b) => (b.durationSec ?? 0) - (a.durationSec ?? 0)
  )[0];
  if (workout) {
    const verb = VERBS[workout.sport];
    const time = workout.durationSec
      ? Math.round(workout.durationSec / 60)
      : null;
    if (verb && workout.distanceM) {
      const distance = formatDistance(workout.distanceM, distanceUnit);
      facts.push(
        `${verb} ${distance}${time ? ` in ${time} ${time === 1 ? "minute" : "minutes"}` : ""}`
      );
    } else {
      facts.push(`trained${time ? ` for ${time} minutes` : ""}`);
    }
  } else if (day.sleep?.asleepMin) {
    facts.push(`slept ${durationText(day.sleep.asleepMin)}`);
  }
  const done = day.tasksDone.length;
  const total = done + day.tasksOpen.length;
  if (done > 0) {
    facts.push(
      done === total
        ? `finished ${total === 1 ? "1 task" : `all ${total} tasks`}`
        : `finished ${done} of ${total} tasks`
    );
  }
  return facts.length > 0 ? `You ${facts.join(" and ")}.` : null;
}

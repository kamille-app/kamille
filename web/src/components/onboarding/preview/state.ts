/**
 * The made-up account behind the first-run previews. It lives in memory, so
 * the preview pages share it and a reload starts over. Nothing is saved.
 */
import { useSyncExternalStore } from "react";
import {
  mondayOnOrBefore,
  addCalendarDays,
  type TrainingWeek,
} from "@/lib/training-week/assemble";
import type { Area, Offers } from "../areas";
import type { Done } from "../StepRunner";

export const SERVERS = {
  full: {
    label: "Every service",
    offers: {
      providers: ["strava", "hevy", "whoop", "todoist", "hardcover", "spotify"],
      bookSearch: true,
      filmSearch: true,
    },
  },
  default: {
    label: "As installed",
    offers: { providers: ["hevy"], bookSearch: false, filmSearch: false },
  },
  none: {
    label: "No services",
    offers: { providers: [], bookSearch: false, filmSearch: false },
  },
} satisfies Record<string, { label: string; offers: Offers }>;
export type ServerName = keyof typeof SERVERS;

export function serverName(value: unknown): ServerName {
  return value === "default" || value === "none" ? value : "full";
}

/** Everything that can be done: the areas, and a friend for the Feed. */
export type DoneId = Area | "feed";

type State = {
  /** Null until the picker is answered. Empty when it is skipped. */
  areas: Area[] | null;
  done: Partial<Record<DoneId, Done>>;
  hidden: boolean;
};

const fresh: State = { areas: null, done: {}, hidden: false };
let state = fresh;
const listeners = new Set<() => void>();

function set(next: Partial<State>) {
  state = { ...state, ...next };
  for (const listener of listeners) listener();
}

export const firstRun = {
  pick: (areas: Area[]) => set({ areas }),
  finish: (id: DoneId, done: Done) =>
    set({ done: { ...state.done, [id]: done } }),
  hide: (hidden: boolean) => set({ hidden }),
  reset: () => set(fresh),
};

export function useFirstRun(): State {
  return useSyncExternalStore(
    (listener) => {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    () => state,
    () => fresh
  );
}

/** The account's first week: empty, but for what was just logged today. */
export function firstWeek(today: string, done: State["done"]): TrainingWeek {
  const weekStart = mondayOnOrBefore(today);
  const { training, food, tasks } = done;
  const linked = training && !training.logged ? "connected" : "disconnected";
  return {
    timeZone: "UTC",
    today,
    weekStart,
    weekEnd: addCalendarDays(weekStart, 6),
    isCurrentWeek: true,
    canGoNext: false,
    previousWeek: addCalendarDays(weekStart, -7),
    nextWeek: null,
    summary: {
      cardio: {
        connection: linked,
        count: training?.logged ? 1 : 0,
        kind: training?.logged
          ? "sessions"
          : linked === "connected"
            ? "empty"
            : "disconnected",
      },
      lifting: { connection: "disconnected", count: 0, kind: "disconnected" },
      recovery: { connection: "disconnected", average: null },
      nutrition: {
        configured: food !== undefined,
        averageCaloriesKcal: food?.logged?.amount ?? null,
        targetCaloriesKcal: null,
        targetProteinG: null,
      },
      tasks: { completed: 0, open: tasks?.logged ? 1 : 0 },
    },
    days: Array.from({ length: 7 }, (_, index) => {
      const date = addCalendarDays(weekStart, index);
      const isToday = date === today;
      return {
        date,
        isToday,
        tasks: { completed: 0, open: isToday && tasks?.logged ? 1 : 0 },
        nutrition:
          isToday && food?.logged
            ? {
                caloriesKcal: food.logged.amount ?? 0,
                proteinG: 0,
                status: "normal",
                logged: true,
              }
            : null,
        whoop: { connection: "disconnected", signal: null },
        cardio: {
          connection: linked,
          activities:
            isToday && training?.logged
              ? [
                  {
                    id: "first",
                    sport: "workout",
                    title: training.logged.name,
                    durationSec: (training.logged.amount ?? 0) * 60 || null,
                    distanceM: null,
                  },
                ]
              : [],
        },
        lifting: { connection: "disconnected", workouts: [] },
      };
    }),
  };
}

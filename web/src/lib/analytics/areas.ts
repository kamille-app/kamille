/**
 * The parts of Kamille that Analytics covers besides workouts. Safe to import
 * on the client: no database code here. Queries live in `./area-queries`.
 */

export const ANALYTICS_AREAS = [
  "nutrition",
  "recovery",
  "reading",
  "watching",
  "tasks",
] as const;

export type AnalyticsArea = (typeof ANALYTICS_AREAS)[number];

export function isAnalyticsArea(value: unknown): value is AnalyticsArea {
  return (
    typeof value === "string" &&
    (ANALYTICS_AREAS as readonly string[]).includes(value)
  );
}

export const AREA_LABEL: Record<AnalyticsArea, string> = {
  nutrition: "Nutrition",
  recovery: "Recovery",
  reading: "Reading",
  watching: "Movies & TV",
  tasks: "Tasks",
};

/** One bucket of an area's series. Averages are null when nothing was logged. */
export type AreaPoint = { ts: string; values: Record<string, number | null> };

export type AreaAnalytics = {
  area: AnalyticsArea;
  /** False when nothing was logged in the range, so the page shows one empty state. */
  hasData: boolean;
  kpis: Record<string, number | null>;
  series: AreaPoint[];
  /** Tasks only: completions by project, most first. */
  top?: Array<{ label: string; count: number }>;
};

export type KpiFormat =
  | "count"
  | "kcal"
  | "grams"
  | "percent"
  | "hours"
  | "ms"
  | "bpm"
  | "stars"
  | "decimal";

export type AreaKpi = { key: string; title: string; format: KpiFormat };

export type AreaChart = {
  key: string;
  title: string;
  description: string;
  yLabel: string;
  /** Counts get whole-number ticks and zero-filled buckets. */
  kind: "count" | "average" | "sum";
  yDecimals?: number;
};

type AreaDefinition = {
  kpis: AreaKpi[];
  charts: AreaChart[];
  /** Completes "… in the last 30 days" in the empty state. */
  emptyTitle: string;
  emptyHint: string;
  emptyAction: { label: string; to: string };
};

export const AREA_DEFINITIONS: Record<AnalyticsArea, AreaDefinition> = {
  nutrition: {
    kpis: [
      { key: "days_logged", title: "Days Logged", format: "count" },
      { key: "avg_calories", title: "Avg Calories", format: "kcal" },
      { key: "avg_protein_g", title: "Avg Protein", format: "grams" },
      { key: "avg_carbs_g", title: "Avg Carbs", format: "grams" },
      { key: "avg_fat_g", title: "Avg Fat", format: "grams" },
    ],
    charts: [
      {
        key: "calories",
        title: "Calories",
        description: "Average per logged day",
        yLabel: "Calories (kcal)",
        kind: "average",
        yDecimals: 0,
      },
      {
        key: "protein_g",
        title: "Protein",
        description: "Average per logged day",
        yLabel: "Protein (g)",
        kind: "average",
        yDecimals: 0,
      },
      {
        key: "days_logged",
        title: "Days Logged",
        description: "Days with at least one food",
        yLabel: "Days",
        kind: "count",
      },
    ],
    emptyTitle: "No food logged",
    emptyHint:
      "Foods you log on the Health page show up here. Days marked incomplete are left out of the averages.",
    emptyAction: { label: "Log food", to: "/dashboard/health" },
  },
  recovery: {
    kpis: [
      { key: "avg_recovery", title: "Avg Recovery", format: "percent" },
      { key: "avg_sleep_hours", title: "Avg Sleep", format: "hours" },
      { key: "avg_hrv_ms", title: "Avg HRV", format: "ms" },
      { key: "avg_resting_hr", title: "Avg Resting HR", format: "bpm" },
      { key: "avg_strain", title: "Avg Strain", format: "decimal" },
    ],
    charts: [
      {
        key: "recovery",
        title: "Recovery",
        description: "Average Whoop recovery score",
        yLabel: "Recovery (%)",
        kind: "average",
        yDecimals: 0,
      },
      {
        key: "sleep_hours",
        title: "Sleep",
        description: "Average time asleep, naps not included",
        yLabel: "Sleep (h)",
        kind: "average",
        yDecimals: 1,
      },
      {
        key: "hrv_ms",
        title: "Heart Rate Variability",
        description: "Average HRV (RMSSD)",
        yLabel: "HRV (ms)",
        kind: "average",
        yDecimals: 0,
      },
      {
        key: "resting_hr",
        title: "Resting Heart Rate",
        description: "Average resting heart rate",
        yLabel: "Resting HR (bpm)",
        kind: "average",
        // Weekly averages sit within a few beats, so whole-number ticks repeat.
        yDecimals: 1,
      },
      {
        key: "strain",
        title: "Strain",
        description: "Average day strain",
        yLabel: "Strain",
        kind: "average",
        yDecimals: 1,
      },
      {
        key: "steps",
        title: "Steps",
        description: "Average steps per day",
        yLabel: "Steps",
        kind: "average",
        yDecimals: 0,
      },
    ],
    emptyTitle: "No Whoop data",
    emptyHint: "Recovery, sleep, and strain from Whoop show up here.",
    emptyAction: { label: "Connect Whoop", to: "/dashboard/integrations" },
  },
  reading: {
    kpis: [
      { key: "books_finished", title: "Books Finished", format: "count" },
      { key: "pages_finished", title: "Pages", format: "count" },
      { key: "avg_rating", title: "Avg Rating", format: "stars" },
      { key: "books_started", title: "Books Started", format: "count" },
      { key: "reading_now", title: "Reading Now", format: "count" },
    ],
    charts: [
      {
        key: "books_finished",
        title: "Books Finished",
        description: "Rereads count each time",
        yLabel: "Books",
        kind: "count",
      },
      {
        key: "pages_finished",
        title: "Pages Finished",
        description: "Page count of each book you finished",
        yLabel: "Pages",
        kind: "sum",
        yDecimals: 0,
      },
    ],
    emptyTitle: "No books finished or started",
    emptyHint:
      "Books you finish, and books you start, show up here once they have dates.",
    emptyAction: { label: "Open Books", to: "/dashboard/books" },
  },
  watching: {
    kpis: [
      { key: "films_watched", title: "Films", format: "count" },
      { key: "episodes_watched", title: "Episodes", format: "count" },
      { key: "hours_watched", title: "Hours Watched", format: "decimal" },
      { key: "avg_rating", title: "Avg Rating", format: "stars" },
      { key: "rewatches", title: "Rewatches", format: "count" },
    ],
    charts: [
      {
        key: "films",
        title: "Films Watched",
        description: "Diary entries with a watch date",
        yLabel: "Films",
        kind: "count",
      },
      {
        key: "episodes",
        title: "Episodes Watched",
        description: "Episodes with a watch date",
        yLabel: "Episodes",
        kind: "count",
      },
      {
        key: "hours",
        title: "Hours Watched",
        description: "Film and episode runtimes added up",
        yLabel: "Hours",
        kind: "sum",
        yDecimals: 1,
      },
    ],
    emptyTitle: "Nothing watched",
    emptyHint:
      "Films and episodes you log with a watch date in Movies & TV show up here.",
    emptyAction: { label: "Open Movies & TV", to: "/dashboard/movies" },
  },
  tasks: {
    kpis: [
      { key: "completed", title: "Tasks Done", format: "count" },
      { key: "avg_per_day", title: "Per Day", format: "decimal" },
      { key: "active_days", title: "Active Days", format: "count" },
      { key: "best_day", title: "Best Day", format: "count" },
      { key: "recurring", title: "Recurring Done", format: "count" },
    ],
    charts: [
      {
        key: "completed",
        title: "Tasks Completed",
        description: "Including each time a recurring task is done",
        yLabel: "Tasks",
        kind: "count",
      },
    ],
    emptyTitle: "No tasks completed",
    emptyHint:
      "Tasks you complete in Kamille or Todoist show up here. Undone completions are left out.",
    emptyAction: { label: "Open Tasks", to: "/dashboard/productivity" },
  },
};

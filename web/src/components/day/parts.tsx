import { Link } from "@tanstack/react-router";
import {
  BookOpen,
  Check,
  Clapperboard,
  Droplet,
  Dumbbell,
  Footprints,
  Moon,
  Music,
  Ruler,
  Utensils,
} from "lucide-react";
import type { ReactNode } from "react";
import { MacroNumbers } from "@/components/nutrition/MacroNumbers";
import { Stars } from "@/components/media/Stars";
import { type DistanceUnit, formatDistance } from "@/lib/fitness/distance";
import { formatPace } from "@/lib/fitness/distance";
import { formatFluid } from "@/lib/nutrition/fluid";
import { cn } from "@/lib/utils";
import {
  type DayFood,
  type DayRecord,
  type DayUndated,
  type DayWorkout,
  durationText,
} from "./day-record";

export type DayArea =
  | "sleep"
  | "workout"
  | "food"
  | "water"
  | "tasks"
  | "music"
  | "books"
  | "watched"
  | "body";

const AREAS: Record<DayArea, { icon: typeof Moon; color: string }> = {
  sleep: { icon: Moon, color: "var(--macro-fiber)" },
  workout: { icon: Dumbbell, color: "var(--macro-protein)" },
  food: { icon: Utensils, color: "var(--macro-calories)" },
  water: { icon: Droplet, color: "var(--fluid-water)" },
  tasks: { icon: Check, color: "var(--success)" },
  music: { icon: Music, color: "var(--macro-fat)" },
  books: { icon: BookOpen, color: "var(--warning)" },
  watched: { icon: Clapperboard, color: "var(--like)" },
  body: { icon: Ruler, color: "var(--muted-foreground)" },
};

const ON_FOOT = new Set(["run", "walk", "hike"]);

/** A done task: the same circle as an open one, filled. */
export function DoneMark() {
  return (
    <span
      aria-hidden="true"
      className="grid size-4 shrink-0 place-items-center rounded-full bg-[var(--success)] text-card"
    >
      <Check className="size-3" strokeWidth={3} />
    </span>
  );
}

/** The round mark of an area. Its colour is the same on the whole page. */
export function AreaIcon({
  area,
  sport,
  className,
}: {
  area: DayArea;
  sport?: string;
  className?: string;
}) {
  const { icon, color } = AREAS[area];
  const Icon = sport && ON_FOOT.has(sport) ? Footprints : icon;
  return (
    <span
      aria-hidden="true"
      className={cn(
        "grid size-8 shrink-0 place-items-center rounded-full",
        className
      )}
      style={{
        color,
        background: `color-mix(in srgb, ${color} 14%, var(--card))`,
      }}
    >
      <Icon className="size-4" />
    </span>
  );
}

export function FoodRows({ foods }: { foods: readonly DayFood[] }) {
  return (
    <ul className="flex flex-col gap-2">
      {foods.map((food) => (
        <li
          className="flex items-start justify-between gap-3 text-sm"
          key={food.id}
        >
          <span className="min-w-0">
            <span className="block">{food.foodName}</span>
            <MacroNumbers of={food} />
          </span>
          {food.servingLabel ? (
            <span className="shrink-0 text-muted-foreground text-xs leading-5">
              {food.servingLabel}
            </span>
          ) : null}
        </li>
      ))}
    </ul>
  );
}

/** What was measured, as pairs. Strength has sets and no distance. */
export function workoutFacts(
  workout: DayWorkout,
  distanceUnit: DistanceUnit
): [label: string, value: string][] {
  const facts: [string, string][] = [];
  if (workout.distanceM) {
    facts.push(["Distance", formatDistance(workout.distanceM, distanceUnit)]);
  }
  if (workout.durationSec) {
    facts.push(["Time", durationText(workout.durationSec / 60)]);
  }
  const pace = ON_FOOT.has(workout.sport)
    ? formatPace(workout.distanceM, workout.durationSec, distanceUnit)
    : null;
  if (pace) {
    facts.push(["Pace", pace]);
  }
  if (workout.setCount > 0) {
    facts.push(["Sets", String(workout.setCount)]);
  }
  return facts;
}

export function WorkoutBox({
  workout,
  distanceUnit,
}: {
  workout: DayWorkout;
  distanceUnit: DistanceUnit;
}) {
  return (
    <Link
      className="surface-content block rounded-[1.25rem] px-4 py-3 outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
      params={{ id: workout.id }}
      to="/dashboard/fitness/workouts/$id"
    >
      <span className="block font-semibold">{workout.title}</span>
      <span className="mt-2 flex flex-wrap gap-x-7 gap-y-2">
        {workoutFacts(workout, distanceUnit).map(([label, value]) => (
          <span className="flex flex-col" key={label}>
            <span className="text-muted-foreground text-xs">{label}</span>
            <span className="metric font-semibold text-xl leading-6">
              {value}
            </span>
          </span>
        ))}
      </span>
    </Link>
  );
}

/** Books, films and measurements. Kamille keeps their date, not their time. */
export function UndatedRows({
  day,
  only,
}: {
  day: DayUndated;
  only?: "books" | "watched" | "body";
}) {
  const rows: {
    key: string;
    area: DayArea;
    title: string;
    detail: ReactNode;
  }[] = [
    ...day.books.map((book) => ({
      key: book.id,
      area: "books" as const,
      title: book.title,
      detail: book.event === "started" ? "Started reading" : "Finished reading",
    })),
    ...day.watched.map((film) => ({
      key: film.id,
      area: "watched" as const,
      title: film.year ? `${film.title} (${film.year})` : film.title,
      detail: (
        <span className="flex flex-wrap items-center gap-x-2">
          {film.rewatch ? "Watched again" : "Watched"}
          {film.rating ? <Stars rating={film.rating} /> : null}
        </span>
      ),
    })),
    ...day.body.map((measure) => ({
      key: measure.name,
      area: "body" as const,
      title: `${measure.value} ${measure.unit}`,
      detail: measure.name,
    })),
  ].filter((row) => !only || row.area === only);
  return (
    <ul className="flex flex-col gap-3">
      {rows.map(({ key, area, title, detail }) => (
        <li className="flex items-center gap-3 text-sm" key={key}>
          <AreaIcon area={area} />
          <span className="min-w-0">
            <span className="block font-medium">{title}</span>
            <span className="block text-muted-foreground text-xs">
              {detail}
            </span>
          </span>
        </li>
      ))}
    </ul>
  );
}

/** "1.7 / 2.0 L", or null when nothing was drunk or set up. */
export function fluidText(day: DayRecord): string | null {
  const { fluid } = day;
  if (!fluid || fluid.totalMl === 0) return null;
  return `${formatFluid(fluid.totalMl, fluid.unit)} / ${formatFluid(fluid.goalMl, fluid.unit)}`;
}

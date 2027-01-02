import { Link, type LinkProps } from "@tanstack/react-router";
import {
  CircleCheck,
  ChevronRight,
  HeartPulse,
  type LucideIcon,
  Moon,
  Utensils,
} from "lucide-react";
import { type ReactNode, useId } from "react";
import { FluidBar } from "@/components/nutrition/FluidCard";
import type { DistanceUnit } from "@/lib/fitness/distance";
import { formatTime } from "@/lib/tasks/view";
import { OpenTasks } from "./DayTimeline";
import {
  clock,
  type DayFood,
  type DayRecord,
  durationText,
  foodTotals,
  listening,
} from "./day-record";
import {
  AreaIcon,
  DoneMark,
  FoodRows,
  fluidText,
  UndatedRows,
  WorkoutBox,
} from "./parts";

type Headline = {
  label: string;
  value: string;
  of?: string;
  icon: LucideIcon;
  color: string;
};

/** The four numbers the landing page's sample day opens with. */
function headlines(day: DayRecord): Headline[] {
  const { sleep, target } = day;
  const tasks = day.tasksDone.length + day.tasksOpen.length;
  const all: (Headline | null)[] = [
    sleep?.asleepMin
      ? {
          label: "Sleep",
          value: durationText(sleep.asleepMin),
          icon: Moon,
          color: "var(--macro-fiber)",
        }
      : null,
    sleep?.recovery == null
      ? null
      : {
          label: "Recovery",
          value: `${Math.round(sleep.recovery)}%`,
          icon: HeartPulse,
          color: "var(--success)",
        },
    day.food.length === 0
      ? null
      : {
          label: "Protein",
          value: `${Math.round(foodTotals(day.food).proteinG)} g`,
          of: target ? `of ${target.proteinG} g` : undefined,
          icon: Utensils,
          color: "var(--macro-calories)",
        },
    tasks === 0
      ? null
      : {
          label: "Tasks",
          value: `${day.tasksDone.length} of ${tasks}`,
          icon: CircleCheck,
          color: "var(--macro-fat)",
        },
  ];
  return all.filter((item) => item !== null);
}

function Section({
  title,
  aside,
  link,
  children,
}: {
  title: string;
  aside?: string | null;
  /** The page these entries come from. */
  link: LinkProps;
  children: ReactNode;
}) {
  const id = useId();
  return (
    <section aria-labelledby={id} className="min-w-0">
      <div className="mb-2.5 flex items-baseline gap-3">
        <h2 className="font-semibold text-lg" id={id}>
          <Link
            {...link}
            className="-mx-1.5 inline-flex items-center gap-0.5 rounded-lg px-1.5 outline-none hover:text-primary focus-visible:ring-2 focus-visible:ring-ring"
          >
            {title}
            <ChevronRight
              aria-hidden="true"
              className="size-4 text-muted-foreground"
            />
          </Link>
        </h2>
        {aside ? (
          <span className="metric min-w-0 truncate text-muted-foreground text-sm">
            {aside}
          </span>
        ) : null}
      </div>
      {children}
    </section>
  );
}

const BOX = "surface-content rounded-[1.25rem] px-4 py-3";

function Food({ day }: { day: DayRecord }) {
  const hours = new Map<number, DayFood[]>();
  for (const food of day.food) {
    hours.set(food.loggedHour, [...(hours.get(food.loggedHour) ?? []), food]);
  }
  const eaten = Math.round(foodTotals(day.food).caloriesKcal);
  const fluid = fluidText(day);
  return (
    <Section
      aside={
        day.food.length === 0
          ? null
          : `${eaten.toLocaleString()}${day.target ? ` / ${day.target.caloriesKcal.toLocaleString()}` : ""} kcal`
      }
      link={{
        to: "/dashboard/health",
        search: { tab: "food", date: day.date },
      }}
      title="Food"
    >
      <div className={BOX}>
        <ul className="divide-y divide-border">
          {[...hours].map(([hour, foods]) => (
            <li
              className="grid grid-cols-[4rem_minmax(0,1fr)] gap-x-2 py-2.5 first:pt-0.5 last:pb-0.5"
              key={hour}
            >
              <span className="metric text-muted-foreground text-sm">
                {formatTime(clock(hour, foods[0]!.loggedMinute))}
              </span>
              <FoodRows foods={foods} />
            </li>
          ))}
        </ul>
        {fluid && day.fluid ? (
          <div className="border-border border-t pt-2.5 pb-1">
            <p className="mb-1.5 flex justify-between text-sm">
              <span className="text-muted-foreground">Fluid</span>
              <span className="metric">{fluid}</span>
            </p>
            <FluidBar fluid={day.fluid} />
          </div>
        ) : null}
      </div>
      {day.foodStatus === "normal" ? null : (
        <p className="mt-2 text-muted-foreground text-sm">
          {day.foodStatus === "fasting"
            ? "Marked as a fasting day."
            : "The food log is marked incomplete."}
        </p>
      )}
    </Section>
  );
}

function Tasks({ day }: { day: DayRecord }) {
  return (
    <Section link={{ to: "/dashboard/productivity" }} title="Tasks">
      <div className={`${BOX} flex flex-col gap-2`}>
        {day.tasksDone.length > 0 ? (
          <ul className="flex flex-col gap-2 text-sm">
            {day.tasksDone.map((task) => (
              <li className="flex items-center gap-3" key={task.id}>
                <DoneMark />
                <span className="min-w-0 flex-1">{task.content}</span>
                <span className="metric shrink-0 text-muted-foreground text-xs">
                  {formatTime(task.at)}
                </span>
              </li>
            ))}
          </ul>
        ) : null}
        <OpenTasks tasks={day.tasksOpen} />
      </div>
    </Section>
  );
}

function Body({ day }: { day: DayRecord }) {
  const { sleep } = day;
  const facts: [string, string][] = [
    ...(sleep?.wokeAt
      ? [["Woke up", formatTime(sleep.wokeAt)] as [string, string]]
      : []),
    ...(sleep?.strain == null
      ? []
      : [["Strain", sleep.strain.toFixed(1)] as [string, string]]),
    ...(sleep?.steps == null
      ? []
      : [["Steps", sleep.steps.toLocaleString()] as [string, string]]),
    ...day.body.map(
      ({ name, value, unit }) => [name, `${value} ${unit}`] as [string, string]
    ),
  ];
  return (
    <Section
      link={{
        to: "/dashboard/health",
        search: { tab: sleep ? "whoop" : "measurements" },
      }}
      title="Body"
    >
      <dl className={`${BOX} grid grid-cols-2 gap-x-6 gap-y-3 sm:grid-cols-4`}>
        {facts.map(([label, value]) => (
          <div key={label}>
            <dt className="text-muted-foreground text-xs">{label}</dt>
            <dd className="metric font-semibold text-lg leading-6">{value}</dd>
          </div>
        ))}
      </dl>
    </Section>
  );
}

/** Take B: the day's numbers, then what each area recorded. */
export function DaySummary({
  day,
  distanceUnit,
}: {
  day: DayRecord;
  distanceUnit: DistanceUnit;
}) {
  const numbers = headlines(day);
  const music = listening(day.plays);
  const missing = [
    day.sleep || day.body.length > 0 ? null : "sleep and body",
    day.workouts.length > 0 ? null : "workouts",
    day.food.length > 0 || fluidText(day) ? null : "food",
    day.tasksDone.length + day.tasksOpen.length > 0 ? null : "tasks",
    music.length > 0 ? null : "music",
    day.books.length > 0 ? null : "books",
    day.watched.length > 0 ? null : "films and TV",
  ].filter((area) => area !== null);

  return (
    <div className="flex min-w-0 flex-col gap-8">
      {numbers.length > 0 ? (
        <dl className="surface-content grid grid-cols-2 gap-x-6 gap-y-5 rounded-[1.25rem] px-5 py-4 lg:flex lg:justify-between lg:px-7 lg:py-5">
          {numbers.map(({ label, value, of, icon: Icon, color }) => (
            <div className="min-w-0 lg:flex-1" key={label}>
              <dt className="flex items-center gap-2 text-muted-foreground text-sm">
                <Icon aria-hidden="true" className="size-4" style={{ color }} />
                {label}
              </dt>
              <dd className="metric mt-1 flex flex-wrap items-baseline gap-x-1.5 font-semibold text-2xl sm:text-3xl">
                {value}
                {of ? (
                  <span className="font-normal text-muted-foreground text-sm">
                    {of}
                  </span>
                ) : null}
              </dd>
            </div>
          ))}
        </dl>
      ) : null}

      <div className="grid min-w-0 items-start gap-8 xl:grid-cols-2">
        <div className="flex min-w-0 flex-col gap-8">
          {day.workouts.length > 0 ? (
            <Section
              link={{ to: "/dashboard/fitness" }}
              title={day.workouts.length === 1 ? "Workout" : "Workouts"}
            >
              <ul className="flex flex-col gap-3">
                {day.workouts.map((workout) => (
                  <li key={workout.id}>
                    <WorkoutBox distanceUnit={distanceUnit} workout={workout} />
                  </li>
                ))}
              </ul>
            </Section>
          ) : null}
          {day.food.length > 0 || fluidText(day) ? <Food day={day} /> : null}
        </div>
        <div className="flex min-w-0 flex-col gap-8">
          {day.tasksDone.length + day.tasksOpen.length > 0 ? (
            <Tasks day={day} />
          ) : null}
          {day.sleep || day.body.length > 0 ? <Body day={day} /> : null}
          {music.length > 0 ? (
            <Section link={{ to: "/dashboard/music" }} title="Music">
              <ul className={`${BOX} flex flex-col gap-3`}>
                {music.map(({ at, artist, songs }) => (
                  <li className="flex items-center gap-3 text-sm" key={at}>
                    <AreaIcon area="music" />
                    <span className="min-w-0 flex-1">
                      <span className="block font-medium">{artist}</span>
                      <span className="block text-muted-foreground text-xs">
                        {songs} {songs === 1 ? "song" : "songs"}
                      </span>
                    </span>
                    <span className="metric text-muted-foreground text-xs">
                      {formatTime(at)}
                    </span>
                  </li>
                ))}
              </ul>
            </Section>
          ) : null}
          {day.books.length > 0 ? (
            <Section link={{ to: "/dashboard/books" }} title="Books">
              <div className={BOX}>
                <UndatedRows day={day} only="books" />
              </div>
            </Section>
          ) : null}
          {day.watched.length > 0 ? (
            <Section link={{ to: "/dashboard/movies" }} title="Films and TV">
              <div className={BOX}>
                <UndatedRows day={day} only="watched" />
              </div>
            </Section>
          ) : null}
        </div>
      </div>

      {missing.length > 0 ? (
        <p className="text-muted-foreground text-sm">
          No entries for{" "}
          {new Intl.ListFormat("en-US", { type: "disjunction" }).format(
            missing
          )}
          .
        </p>
      ) : null}
    </div>
  );
}

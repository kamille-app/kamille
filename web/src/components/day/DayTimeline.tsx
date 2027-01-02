import { Link, type LinkProps } from "@tanstack/react-router";
import type { ReactNode } from "react";
import type { DistanceUnit } from "@/lib/fitness/distance";
import { formatFluid } from "@/lib/nutrition/fluid";
import { formatTime } from "@/lib/tasks/view";
import { cn } from "@/lib/utils";
import {
  type DayMoment,
  type DayRecord,
  dayMoments,
  dayParts,
  durationText,
  foodTotals,
} from "./day-record";
import {
  AreaIcon,
  type DayArea,
  FoodRows,
  fluidText,
  UndatedRows,
  WorkoutBox,
} from "./parts";

const AREA: Record<DayMoment["kind"], DayArea> = {
  woke: "sleep",
  workout: "workout",
  meal: "food",
  water: "water",
  tasks: "tasks",
  music: "music",
};

/** Time, mark and entry. On a phone the time goes above the entry. */
function Row({
  time,
  mark,
  small = false,
  children,
}: {
  time?: string;
  mark: ReactNode;
  /** One line of text: centre it on its mark. */
  small?: boolean;
  children: ReactNode;
}) {
  return (
    <li className="group/row relative grid grid-cols-[2rem_minmax(0,1fr)] gap-x-3 pb-5 last:pb-0 sm:grid-cols-[4.5rem_2rem_minmax(0,1fr)]">
      <span
        aria-hidden="true"
        className="absolute top-8 bottom-0 left-[calc(1rem-0.5px)] w-px bg-border group-last/row:hidden sm:left-[calc(6.25rem-0.5px)]"
      />
      <span className="metric hidden pt-1.5 text-right text-muted-foreground text-sm sm:block">
        {time}
      </span>
      {mark}
      <div className={cn("min-w-0 text-sm", small && "sm:pt-1.5")}>
        {time ? (
          <span className="metric mb-1 block text-muted-foreground text-xs leading-4 sm:hidden">
            {time}
          </span>
        ) : null}
        {children}
      </div>
    </li>
  );
}

function Moment({
  moment,
  distanceUnit,
  fluidUnit,
}: {
  moment: DayMoment;
  distanceUnit: DistanceUnit;
  fluidUnit: "ml" | "fl_oz";
}) {
  switch (moment.kind) {
    case "woke": {
      const { asleepMin, recovery } = moment.sleep;
      return (
        <>
          <p className="font-medium">Woke up</p>
          <p className="text-muted-foreground">
            {[
              asleepMin ? `${durationText(asleepMin)} of sleep` : null,
              recovery == null ? null : `${Math.round(recovery)}% recovery`,
            ]
              .filter(Boolean)
              .join(" · ")}
          </p>
        </>
      );
    }
    case "workout":
      return (
        <WorkoutBox distanceUnit={distanceUnit} workout={moment.workout} />
      );
    case "meal":
      return (
        <>
          <FoodRows foods={moment.foods} />
          {moment.foods.length > 1 || moment.waterMl > 0 ? (
            <p className="metric mt-1.5 text-muted-foreground text-xs">
              {[
                moment.foods.length > 1
                  ? `${Math.round(foodTotals(moment.foods).caloriesKcal).toLocaleString()} kcal together`
                  : null,
                moment.waterMl > 0
                  ? `With ${formatFluid(moment.waterMl, fluidUnit)} of water`
                  : null,
              ]
                .filter(Boolean)
                .join(". ")}
            </p>
          ) : null}
        </>
      );
    case "water":
      return <p>{formatFluid(moment.ml, fluidUnit)} of water</p>;
    case "music":
      return (
        <>
          <p className="font-medium">{moment.artist}</p>
          <p className="text-muted-foreground">
            {moment.songs === 1
              ? "1 song"
              : `${moment.songs} songs, until ${formatTime(moment.until)}`}
          </p>
        </>
      );
    case "tasks":
      return moment.tasks.length === 1 ? (
        <p>{moment.tasks[0]!.content}</p>
      ) : (
        <>
          <p className="font-medium">{moment.tasks.length} tasks done</p>
          <ul className="mt-1 flex flex-col gap-1">
            {moment.tasks.map((task) => (
              <li className="flex gap-3" key={task.id}>
                <span className="metric w-16 shrink-0 text-muted-foreground">
                  {formatTime(task.at)}
                </span>
                <span className="min-w-0">{task.content}</span>
              </li>
            ))}
          </ul>
        </>
      );
  }
}

/** Where an entry is kept and can be changed. A workout has its own page. */
function entryLink(moment: DayMoment, date: string): LinkProps | null {
  switch (moment.kind) {
    case "woke":
      return { to: "/dashboard/health", search: { tab: "whoop" } };
    case "meal":
    case "water":
      return { to: "/dashboard/health", search: { tab: "food", date } };
    case "tasks":
      return { to: "/dashboard/productivity" };
    case "music":
      return { to: "/dashboard/music" };
    case "workout":
      return null;
  }
}

function Entry({
  link,
  children,
}: {
  link: LinkProps | null;
  children: ReactNode;
}) {
  return link ? (
    <Link
      {...link}
      className="-mx-2.5 -my-1 block rounded-xl px-2.5 py-1 outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring"
    >
      {children}
    </Link>
  ) : (
    children
  );
}

function isSmall(moment: DayMoment): boolean {
  return (
    moment.kind === "water" ||
    (moment.kind === "tasks" && moment.tasks.length === 1)
  );
}

/** Take A: the day as it went, with its totals beside it. */
export function DayTimeline({
  day,
  now,
  distanceUnit,
}: {
  day: DayRecord;
  /** The time, while the day is still going on. */
  now?: string;
  distanceUnit: DistanceUnit;
}) {
  const parts = dayParts(dayMoments(day));
  const undated = day.books.length + day.watched.length + day.body.length > 0;
  return (
    <div className="grid min-w-0 gap-8 xl:grid-cols-[minmax(0,1fr)_17rem] xl:gap-12">
      <div className="flex min-w-0 max-w-3xl flex-col gap-7">
        {parts.map(({ part, rows }) => (
          <section aria-labelledby={`day-${part}`} key={part}>
            <h2 className="mb-4 font-semibold text-lg" id={`day-${part}`}>
              {part}
            </h2>
            <ol>
              {rows.map((row) =>
                row.kind === "quiet" ? (
                  <Row
                    key={`quiet-${row.until}`}
                    mark={
                      <span
                        aria-hidden="true"
                        className="mx-auto my-2.5 size-3 rounded-full border-2 border-border bg-background"
                      />
                    }
                    small
                  >
                    <p className="text-muted-foreground max-sm:pt-1.5">
                      Quiet until {formatTime(row.until)}
                    </p>
                  </Row>
                ) : (
                  <Row
                    key={`${row.moment.kind}-${row.moment.at}`}
                    mark={
                      <AreaIcon
                        area={AREA[row.moment.kind]}
                        sport={
                          row.moment.kind === "workout"
                            ? row.moment.workout.sport
                            : undefined
                        }
                      />
                    }
                    small={isSmall(row.moment)}
                    time={formatTime(row.moment.at)}
                  >
                    <Entry link={entryLink(row.moment, day.date)}>
                      <Moment
                        distanceUnit={distanceUnit}
                        fluidUnit={day.fluid?.unit ?? "ml"}
                        moment={row.moment}
                      />
                    </Entry>
                  </Row>
                )
              )}
            </ol>
          </section>
        ))}
        {now ? <NowLine day={day} now={now} /> : null}
      </div>

      <aside
        aria-label="Totals"
        className="flex min-w-0 flex-col gap-7 max-xl:border-border max-xl:border-t max-xl:pt-7 sm:max-xl:grid sm:max-xl:grid-cols-2"
      >
        <Totals day={day} />
        {undated ? (
          <section>
            <h2 className="mb-3 font-semibold text-lg">Also on this day</h2>
            <UndatedRows day={day} />
          </section>
        ) : null}
        {!now && day.tasksOpen.length > 0 ? (
          <section>
            <h2 className="mb-3 font-semibold text-lg">Still open</h2>
            <OpenTasks tasks={day.tasksOpen} />
          </section>
        ) : null}
      </aside>
    </div>
  );
}

export function OpenTasks({ tasks }: { tasks: DayRecord["tasksOpen"] }) {
  return (
    <ul className="flex flex-col gap-2 text-sm">
      {tasks.map((task) => (
        <li className="flex items-center gap-3" key={task.id}>
          <span
            aria-hidden="true"
            className="size-4 shrink-0 rounded-full border-[1.5px] border-muted-foreground"
          />
          {task.content}
        </li>
      ))}
    </ul>
  );
}

function NowLine({ day, now }: { day: DayRecord; now: string }) {
  return (
    <section aria-labelledby="day-now">
      <h2
        className="flex items-center gap-3 font-semibold text-primary text-sm"
        id="day-now"
      >
        <span className="metric sm:w-[4.5rem] sm:text-right">
          {formatTime(now)}
        </span>
        <span>Now</span>
        <span aria-hidden="true" className="h-px flex-1 bg-primary/40" />
      </h2>
      {day.tasksOpen.length > 0 ? (
        <div className="mt-4 sm:pl-32">
          <p className="mb-2 text-muted-foreground text-sm">Still to do</p>
          <OpenTasks tasks={day.tasksOpen} />
        </div>
      ) : null}
    </section>
  );
}

/** Only what is recorded, so a missing watch leaves no row of dashes. */
export function dayTotals(day: DayRecord): [label: string, value: string][] {
  const totals: [string, string | null][] = [];
  const { sleep, target } = day;
  const eaten = foodTotals(day.food);
  totals.push(
    ["Sleep", sleep?.asleepMin ? durationText(sleep.asleepMin) : null],
    [
      "Recovery",
      sleep?.recovery == null ? null : `${Math.round(sleep.recovery)}%`,
    ],
    ["Strain", sleep?.strain == null ? null : sleep.strain.toFixed(1)],
    ["Steps", sleep?.steps == null ? null : sleep.steps.toLocaleString()],
    [
      "Calories",
      day.food.length === 0
        ? null
        : `${Math.round(eaten.caloriesKcal).toLocaleString()}${target ? ` / ${target.caloriesKcal.toLocaleString()}` : ""}`,
    ],
    [
      "Protein",
      day.food.length === 0
        ? null
        : `${Math.round(eaten.proteinG)}${target ? ` / ${target.proteinG}` : ""} g`,
    ],
    ["Fluid", fluidText(day)],
    [
      "Tasks",
      day.tasksDone.length + day.tasksOpen.length === 0
        ? null
        : `${day.tasksDone.length} of ${day.tasksDone.length + day.tasksOpen.length}`,
    ]
  );
  return totals.filter((row): row is [string, string] => row[1] !== null);
}

function Totals({ day }: { day: DayRecord }) {
  const totals = dayTotals(day);
  if (totals.length === 0) return null;
  return (
    <section>
      <h2 className="mb-1.5 font-semibold text-lg">Totals</h2>
      <dl className="divide-y divide-border text-sm">
        {totals.map(([label, value]) => (
          <div
            className="flex items-baseline justify-between gap-3 py-2"
            key={label}
          >
            <dt className="text-muted-foreground">{label}</dt>
            <dd className="metric font-medium">{value}</dd>
          </div>
        ))}
      </dl>
      {day.foodStatus === "normal" ? null : (
        <p className="mt-1 text-muted-foreground text-xs">
          {day.foodStatus === "fasting"
            ? "Marked as a fasting day."
            : "The food log is marked incomplete."}
        </p>
      )}
    </section>
  );
}

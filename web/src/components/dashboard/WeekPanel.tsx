import { useProvider } from "@/lib/integrations/availability";
import { Link } from "@tanstack/react-router";
import {
  Cloud,
  CloudDrizzle,
  CloudFog,
  CloudLightning,
  CloudRain,
  CloudSnow,
  CloudSun,
  type LucideIcon,
  Sun,
} from "lucide-react";
import type { ReactNode } from "react";
import { DayEvents } from "@/components/calendar/DayEvents";
import {
  type CalendarView,
  NO_CALENDAR,
} from "@/components/calendar/use-calendar";
import { WeekSwitcher } from "@/components/dashboard/WeekSwitcher";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { formatWeekRange } from "@/lib/analytics/week-series";
import type { DistanceUnit } from "@/lib/fitness/distance";
import { formatDistance } from "@/lib/fitness/distance";
import { kgToLbs, type WeightUnit } from "@/lib/fitness/weight";
import type { DayEvent } from "@/lib/calendar/days";
import {
  type CardioEntry,
  type LiftingEntry,
  taskFraction,
  type TrainingWeek,
  type TrainingWeekDay,
} from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";
import type { WeatherDay, WeatherRangeResponse } from "@/lib/weather/client";
import { type WeatherKind, weatherKind } from "@/lib/weather/codes";
import { type TemperatureUnit } from "@/lib/weather/units";
import { TodayRow } from "./TodayRow";
import { weatherSummary } from "./weather-summary";

const SPORT_LABELS: Record<string, string> = {
  run: "Run",
  ride: "Ride",
  walk: "Walk",
  hike: "Hike",
  swim: "Swim",
  strength: "Lift",
  workout: "Lift",
  weighttraining: "Lift",
};

type SummaryPiece = {
  key: string;
  before: string;
  value: string | null;
  after: string;
  toIntegrations?: boolean;
};

export type WeekPanelProps = {
  /** The daily streak and the weekly goals, beside Today or above it. */
  streakAndGoals?: ReactNode;
  week: TrainingWeek;
  distanceUnit: DistanceUnit;
  weightUnit: WeightUnit;
  /** Absent while loading or when it failed: the week shows without it. */
  weather?: WeatherRangeResponse;
  /** Absent for a week drawn without a signed-in account's calendar. */
  calendar?: CalendarView;
  /**
   * The current week, independent of the week being browsed. Absent while
   * that request is still loading.
   */
  today?: {
    week: TrainingWeek;
    weather?: WeatherRangeResponse;
    /** Today's fluid with its water buttons, shown in the Today card. */
    fluid?: ReactNode;
  };
  /** Keeps Today's place while `today` is absent. */
  todayFallback?: ReactNode;
  onPrevious: () => void;
  onNext: () => void;
  onThisWeek: () => void;
};

function dayParts(date: string): {
  weekday: string;
  weekdayShort: string;
  monthDay: string;
  full: string;
} {
  const [year, month, day] = date.split("-").map(Number);
  const local = new Date(year, month - 1, day);
  return {
    weekday: local.toLocaleDateString(undefined, { weekday: "long" }),
    weekdayShort: local.toLocaleDateString(undefined, { weekday: "short" }),
    monthDay: local.toLocaleDateString(undefined, {
      month: "short",
      day: "numeric",
    }),
    full: local.toLocaleDateString(undefined, {
      weekday: "long",
      month: "long",
      day: "numeric",
    }),
  };
}

/** Same accessible name the day row used: "Today, …" or the long date. */
export function trainingDayAriaLabel(date: string, isToday: boolean): string {
  const full = dayParts(date).full;
  return isToday ? `Today, ${full}` : full;
}

/** How many of the seven recovery segments are filled. Scores sit on 0–100. */
export function filledRecoverySegments(score: number): number {
  if (!Number.isFinite(score)) {
    return 0;
  }
  return Math.max(0, Math.min(7, Math.round((score / 100) * 7)));
}

function sportLabel(sport: string): string {
  const key = sport.trim().toLowerCase();
  if (SPORT_LABELS[key]) {
    return SPORT_LABELS[key];
  }
  if (!key) {
    return "Activity";
  }
  return key.charAt(0).toUpperCase() + key.slice(1);
}

function distanceValue(
  distanceM: number | null,
  unit: DistanceUnit
): string | null {
  if (distanceM == null) {
    return null;
  }
  const formatted = formatDistance(distanceM, unit);
  return formatted === "-" ? null : formatted;
}

/**
 * Whole kilograms or pounds with a thousands separator. The shared
 * `formatVolume` keeps one decimal for workout pages and emails.
 */
function chipVolume(volumeKg: number, unit: WeightUnit): string | null {
  if (!(volumeKg > 0)) {
    return null;
  }
  const amount = unit === "lbs" ? kgToLbs(volumeKg) : volumeKg;
  if (amount == null || !Number.isFinite(amount)) {
    return null;
  }
  return `${Math.round(amount).toLocaleString()} ${unit}`;
}

function formatStrain(value: number): string {
  return value.toLocaleString(undefined, {
    minimumFractionDigits: 1,
    maximumFractionDigits: 1,
  });
}

function formatSteps(value: number): string {
  return Math.round(value).toLocaleString();
}

function formatCalories(value: number): string {
  return Math.round(value).toLocaleString();
}

function nutritionValue(
  nutrition: NonNullable<TrainingWeekDay["nutrition"]>
): string {
  if (nutrition.status === "fasting") {
    return "Fasting";
  }
  if (nutrition.status === "incomplete") {
    return "Incomplete";
  }
  return formatCalories(nutrition.caloriesKcal);
}

function summaryPieces(week: TrainingWeek): SummaryPiece[] {
  const pieces: SummaryPiece[] = [];
  const { cardio, lifting, recovery } = week.summary;
  if (cardio.connection === "disconnected" && cardio.count === 0) {
    pieces.push({
      key: "strava",
      before: "",
      value: null,
      after: "",
      toIntegrations: true,
    });
  } else {
    pieces.push({
      key: "cardio",
      before: "",
      value: String(cardio.count),
      after: " cardio",
    });
  }
  if (lifting.connection === "disconnected" && lifting.count === 0) {
    pieces.push({
      key: "hevy",
      before: "",
      value: null,
      after: "",
      toIntegrations: true,
    });
  } else {
    pieces.push({
      key: "lifting",
      before: "",
      value: String(lifting.count),
      after: " lifting",
    });
  }
  if (recovery.connection === "connected" && recovery.average != null) {
    pieces.push({
      key: "recovery",
      before: "",
      value: `${Math.round(recovery.average)}%`,
      after: " avg recovery",
    });
  }
  if (
    week.summary.nutrition.configured &&
    week.summary.nutrition.averageCaloriesKcal != null
  ) {
    pieces.push({
      key: "nutrition",
      before: "",
      value: formatCalories(week.summary.nutrition.averageCaloriesKcal),
      after: " kcal/day",
    });
  }
  const tasks = week.summary.tasks;
  if (tasks.completed + tasks.open > 0) {
    pieces.push({
      key: "tasks",
      before: "",
      value: taskFraction(tasks),
      after: " tasks done",
    });
  }
  const counter = week.days.find((day) => day.privateCounter)?.privateCounter;
  if (counter) {
    const total = week.days.reduce(
      (sum, day) => sum + (day.privateCounter?.count ?? 0),
      0
    );
    pieces.push({
      key: "private-counter",
      before: counter.label + " ",
      value: String(total),
      after: "",
    });
  }
  return pieces;
}

function integrationLabel(key: string): string {
  return key === "hevy" ? "Connect Hevy" : "Connect Strava";
}

function WeekSummary({ week }: { week: TrainingWeek }) {
  const hevy = useProvider("hevy");
  const strava = useProvider("strava");
  const pieces = summaryPieces(week).filter(
    ({ key }) => (key !== "hevy" || hevy) && (key !== "strava" || strava)
  );
  if (pieces.length === 0) {
    return null;
  }
  return (
    <p
      className="metric grid min-w-0 grid-cols-2 gap-x-4 gap-y-1 text-foreground text-sm md:flex md:flex-wrap md:items-baseline md:gap-x-3"
      data-testid="week-summary"
    >
      {pieces.map((piece, index) => (
        <span className="inline-flex items-baseline gap-x-3" key={piece.key}>
          {index > 0 ? (
            <span aria-hidden="true" className="max-md:hidden">
              ·
            </span>
          ) : null}
          {piece.toIntegrations ? (
            <Link
              className="underline-offset-4 hover:underline"
              to="/dashboard/integrations"
            >
              {integrationLabel(piece.key)}
            </Link>
          ) : (
            <span>
              {piece.before}
              {piece.value != null ? (
                <strong className="font-semibold">{piece.value}</strong>
              ) : null}
              {piece.after}
            </span>
          )}
        </span>
      ))}
    </p>
  );
}

function RecoveryBar({ score }: { score: number }) {
  const filled = filledRecoverySegments(score);
  return (
    <div
      aria-hidden="true"
      className="grid grid-cols-7 gap-0.5"
      data-testid="recovery-bar"
    >
      {Array.from({ length: 7 }, (_, index) => (
        <span
          className={cn(
            "h-1 rounded-sm",
            index < filled ? "bg-foreground" : "bg-muted"
          )}
          data-filled={index < filled ? "true" : "false"}
          key={index}
        />
      ))}
    </div>
  );
}

type SessionChip = {
  id: string;
  type: string;
  value: string | null;
  title: string | null;
};

function sessionsForDay(
  day: TrainingWeekDay,
  distanceUnit: DistanceUnit,
  weightUnit: WeightUnit
): SessionChip[] {
  const cardio: SessionChip[] = day.cardio.activities.map((item) =>
    cardioChip(item, distanceUnit)
  );
  const lifting: SessionChip[] = day.lifting.workouts.map((item) =>
    liftingChip(item, weightUnit)
  );
  return [...cardio, ...lifting];
}

function cardioChip(item: CardioEntry, unit: DistanceUnit): SessionChip {
  return {
    id: item.id,
    type: sportLabel(item.sport),
    value: distanceValue(item.distanceM, unit),
    title: item.title,
  };
}

function liftingChip(item: LiftingEntry, unit: WeightUnit): SessionChip {
  return {
    id: item.id,
    type: "Lift",
    value: chipVolume(item.volumeKg, unit),
    title: item.title,
  };
}

function WorkoutChip({ session }: { session: SessionChip }) {
  const label = session.value
    ? `${session.type} ${session.value}`
    : session.type;
  return (
    <Link
      className="flex min-w-0 items-center justify-between gap-1 rounded-md bg-muted px-1.5 py-1 text-muted-foreground text-xs leading-4 hover:bg-accent hover:text-foreground"
      params={{ id: session.id }}
      title={session.title ? `${label} · ${session.title}` : label}
      to="/dashboard/fitness/workouts/$id"
    >
      <span className="truncate">{session.type}</span>
      {session.value ? (
        <span className="metric shrink-0 text-foreground">{session.value}</span>
      ) : null}
    </Link>
  );
}

function DayTile({ day }: { day: TrainingWeekDay }) {
  const signal =
    day.whoop.connection === "connected" && day.whoop.signal
      ? day.whoop.signal
      : null;
  const recovery =
    signal?.recoveryScore != null && Number.isFinite(signal.recoveryScore)
      ? signal.recoveryScore
      : null;
  const strain =
    signal?.strain != null && Number.isFinite(signal.strain)
      ? signal.strain
      : null;
  const steps =
    signal?.stepCount != null && Number.isFinite(signal.stepCount)
      ? signal.stepCount
      : null;
  const nutrition = day.nutrition?.logged ? day.nutrition : null;
  const tasks = day.tasks.completed + day.tasks.open > 0 ? day.tasks : null;
  if (
    recovery == null &&
    strain == null &&
    steps == null &&
    nutrition == null &&
    tasks == null &&
    !day.privateCounter
  ) {
    return null;
  }

  return (
    <div
      className="mt-auto flex min-h-32 flex-col gap-2 rounded-xl bg-background p-2.5 max-lg:min-h-0"
      data-testid="day-tile"
    >
      {recovery != null ? (
        <div className="flex flex-col gap-1.5">
          <div className="flex items-baseline justify-between gap-2">
            <span className="text-muted-foreground text-xs">Recovery</span>
            <span className="metric text-xl leading-none">
              {Math.round(recovery)}%
            </span>
          </div>
          <RecoveryBar score={recovery} />
        </div>
      ) : null}
      {strain != null ||
      steps != null ||
      nutrition != null ||
      tasks != null ||
      day.privateCounter ? (
        <div
          className={cn(
            "flex flex-col gap-1 max-lg:grid max-lg:grid-cols-3 max-lg:gap-2",
            recovery != null && "border-border border-t pt-2"
          )}
        >
          {strain != null ? (
            <DayMetric label="Strain" value={formatStrain(strain)} />
          ) : null}
          {steps != null ? (
            <DayMetric label="Steps" value={formatSteps(steps)} />
          ) : null}
          {nutrition != null ? (
            <div className="flex items-center justify-between gap-2 text-xs max-lg:flex-col max-lg:items-start max-lg:gap-0.5">
              <span className="text-muted-foreground">Calories</span>
              <Link
                className="metric text-foreground hover:underline"
                search={{ tab: "food", date: day.date }}
                to="/dashboard/health"
              >
                {nutritionValue(nutrition)}
              </Link>
            </div>
          ) : null}
          {day.privateCounter ? (
            <DayMetric
              label={day.privateCounter.label}
              value={String(day.privateCounter.count)}
            />
          ) : null}
          {tasks != null ? (
            <DayMetric label="Tasks" value={taskFraction(tasks)} />
          ) : null}
        </div>
      ) : null}
    </div>
  );
}

function DayMetric({ label, value }: { label: string; value: string }) {
  return (
    <div className="flex items-center justify-between gap-2 text-xs max-lg:flex-col max-lg:items-start max-lg:gap-0.5">
      <span className="text-muted-foreground">{label}</span>
      <span className="metric text-foreground">{value}</span>
    </div>
  );
}

const WEATHER_ICONS: Record<WeatherKind, LucideIcon> = {
  clear: Sun,
  "partly-cloudy": CloudSun,
  cloudy: Cloud,
  fog: CloudFog,
  drizzle: CloudDrizzle,
  rain: CloudRain,
  snow: CloudSnow,
  thunder: CloudLightning,
};

export { weatherSummary };

function DayWeather({
  day,
  unit,
  className,
}: {
  day: WeatherDay | undefined;
  unit: TemperatureUnit;
  className?: string;
}) {
  if (!day) {
    return null;
  }
  const summary = weatherSummary(day, unit);
  if (!summary) {
    return null;
  }
  const Icon = WEATHER_ICONS[weatherKind(day.weatherCode)];
  return (
    <p
      aria-label={summary.text}
      className={cn(
        "metric flex items-center gap-1 whitespace-nowrap text-muted-foreground text-xs leading-4",
        className
      )}
      data-kind={day.kind}
      data-testid="day-weather"
      title={summary.text}
    >
      <Icon aria-hidden="true" className="size-3.5 shrink-0" />
      <span className="text-foreground">
        {summary.high != null ? `${summary.high}°` : "–"}
      </span>
      <span aria-hidden="true">/</span>
      <span>{summary.low != null ? `${summary.low}°` : "–"}</span>
    </p>
  );
}

/**
 * Desktop columns are one line: "Thursday (Dec 17)". The day cell is the
 * container, and every column is the same width, so they switch together.
 * The full weekday shows once the cell can hold the longest English name
 * plus a date like "Sep 30" (about 8.1rem); a narrower column uses the short
 * weekday ("Thu (Dec 17)") and still does not wrap. The date stays whole.
 * Phones keep the stacked label: full weekday, then the date on the next
 * line, with no parentheses. A future day on a phone stays on one row.
 */
function DayHeading({
  weekday,
  weekdayShort,
  monthDay,
  emphasized,
  future,
  weather,
}: {
  weekday: string;
  weekdayShort: string;
  monthDay: string;
  emphasized: boolean;
  future: boolean;
  /** Drawn under the date on phones (beside it for a future day). */
  weather?: ReactNode;
}) {
  const nameTone = emphasized ? "text-foreground" : "text-muted-foreground";
  return (
    <>
      <p className="hidden min-w-0 items-baseline gap-x-1 whitespace-nowrap leading-4 lg:flex">
        <span
          className={cn(
            "hidden min-w-0 truncate text-sm lg:@[8.1rem]/day:inline",
            nameTone
          )}
        >
          {weekday}
        </span>
        <span
          className={cn(
            "min-w-0 truncate text-sm lg:@[8.1rem]/day:hidden",
            nameTone
          )}
        >
          {weekdayShort}
        </span>
        <span className="shrink-0 text-muted-foreground text-xs">
          ({monthDay})
        </span>
      </p>
      <div
        className={cn(
          "flex flex-col items-start gap-1 lg:hidden",
          future
            ? "max-lg:w-auto max-lg:flex-row max-lg:items-baseline max-lg:gap-2"
            : "max-lg:w-24 max-lg:shrink-0"
        )}
      >
        <span className={cn("text-sm leading-4", nameTone)}>{weekday}</span>
        <span className="text-muted-foreground text-xs leading-4">
          {monthDay}
        </span>
        {weather}
      </div>
    </>
  );
}

function DayColumn({
  day,
  today,
  distanceUnit,
  weightUnit,
  weather,
  temperatureUnit,
  events,
  eventsPending,
}: {
  day: TrainingWeekDay;
  today: string;
  distanceUnit: DistanceUnit;
  weightUnit: WeightUnit;
  weather: WeatherDay | undefined;
  temperatureUnit: TemperatureUnit;
  events: DayEvent[];
  eventsPending: boolean;
}) {
  const parts = dayParts(day.date);
  const isFuture = day.date > today;
  const sessions = isFuture
    ? []
    : sessionsForDay(day, distanceUnit, weightUnit);
  const showRest = !isFuture && day.date < today && sessions.length === 0;

  return (
    <li
      aria-current={day.isToday ? "date" : undefined}
      aria-label={trainingDayAriaLabel(day.date, day.isToday)}
      className={cn(
        "@container/day flex h-full min-w-0 flex-col gap-2 border-border border-r p-3 last:border-r-0",
        "max-lg:flex-row max-lg:gap-3 max-lg:border-r-0 max-lg:border-b max-lg:last:border-b-0",
        isFuture && "max-lg:py-2.5",
        day.isToday && "bg-primary/10"
      )}
      data-date={day.date}
    >
      <DayHeading
        emphasized={day.isToday}
        // With events beside it, a future day takes the same two-part row
        // on phones as the days before it.
        future={isFuture && events.length === 0}
        monthDay={parts.monthDay}
        weather={<DayWeather day={weather} unit={temperatureUnit} />}
        weekday={parts.weekday}
        weekdayShort={parts.weekdayShort}
      />
      <DayWeather
        className="hidden lg:flex"
        day={weather}
        unit={temperatureUnit}
      />
      {isFuture ? (
        events.length > 0 || eventsPending ? (
          <div
            className={cn("min-w-0 flex-1", eventsPending && "max-lg:hidden")}
          >
            <DayEvents events={events} pending={eventsPending} />
          </div>
        ) : null
      ) : (
        <div className="flex min-w-0 flex-1 flex-col gap-2">
          <DayEvents events={events} pending={eventsPending} />
          {sessions.length > 0 ? (
            <div className="flex flex-col gap-1">
              {sessions.map((session) => (
                <WorkoutChip key={session.id} session={session} />
              ))}
            </div>
          ) : showRest ? (
            <p className="flex h-11 items-center justify-center rounded-md bg-muted text-muted-foreground text-xs max-lg:h-8">
              Rest day
            </p>
          ) : null}
          <DayTile day={day} />
        </div>
      )}
    </li>
  );
}

/**
 * Today at three quarters of the width, with the streak and goals beside it
 * and as high. In less than 56rem they are stacked, the streak and goals first.
 */
function TopRow({
  today,
  streakAndGoals,
}: {
  today: ReactNode;
  streakAndGoals: ReactNode;
}) {
  if (!today || !streakAndGoals) {
    return today || streakAndGoals;
  }
  return (
    <div className="@container min-w-0">
      <div className="grid gap-6 @4xl:grid-cols-[minmax(0,3fr)_minmax(0,1fr)]">
        {today}
        <div className="grid min-w-0 @max-4xl:order-first">
          {streakAndGoals}
        </div>
      </div>
    </div>
  );
}

export function WeekPanel({
  streakAndGoals,
  week,
  distanceUnit,
  weightUnit,
  weather,
  calendar = NO_CALENDAR,
  today,
  todayFallback,
  onPrevious,
  onNext,
  onThisWeek,
}: WeekPanelProps) {
  const rangeLabel = formatWeekRange(
    week.weekStart,
    week.weekStart.slice(0, 4) !== week.today.slice(0, 4)
  );

  const weatherByDate = new Map(
    (weather?.days ?? []).map((day) => [day.date, day])
  );
  const temperatureUnit = weather?.temperatureUnit ?? "c";
  const todayDay = today?.week.days.find(
    (day) => day.date === today.week.today
  );
  const todayWeather = today?.weather?.days.find(
    (day) => day.date === today?.week.today
  );

  const todayCard =
    today && todayDay ? (
      <TodayRow
        day={todayDay}
        distanceUnit={distanceUnit}
        targetCaloriesKcal={today.week.summary.nutrition.targetCaloriesKcal}
        targetProteinG={today.week.summary.nutrition.targetProteinG}
        temperatureUnit={today.weather?.temperatureUnit ?? "c"}
        fluid={today.fluid}
        weatherDay={todayWeather}
        weightUnit={weightUnit}
      />
    ) : (
      todayFallback
    );

  return (
    <section className="flex min-w-0 flex-col gap-6">
      <DocumentTitle parts={[rangeLabel, "Dashboard"]} />
      <PageHeader
        subtitle="Training, food, and recovery for this week"
        title={rangeLabel}
      />
      <TopRow streakAndGoals={streakAndGoals} today={todayCard} />
      <div className="surface-content min-w-0 overflow-hidden rounded-[1.25rem]">
        <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-border border-b px-4 py-2 max-md:flex-col max-md:items-start max-md:gap-y-1 max-md:pb-3">
          {/* The week stepper is the card's own header, so the page has one
              "This week" and not a second label under the arrows. */}
          <div
            className="-ml-2 flex min-w-0 flex-wrap items-center gap-x-1"
            data-testid="week-label"
          >
            <WeekSwitcher
              canGoNext={week.canGoNext && week.nextWeek != null}
              isCurrentWeek={week.isCurrentWeek}
              onNext={onNext}
              onPrevious={onPrevious}
              onThisWeek={onThisWeek}
            />
            {weather && weather.location == null ? (
              <p className="text-muted-foreground text-sm">
                <Link
                  className="underline-offset-4 hover:text-foreground hover:underline"
                  to="/dashboard/settings/weather"
                >
                  Add weather
                </Link>
              </p>
            ) : null}
          </div>
          <WeekSummary week={week} />
        </div>
        <ul className="flex flex-col lg:grid lg:grid-cols-7 lg:items-stretch">
          {week.days.map((day) => (
            <DayColumn
              day={day}
              distanceUnit={distanceUnit}
              events={calendar.days.get(day.date) ?? []}
              eventsPending={calendar.pending}
              key={day.date}
              temperatureUnit={temperatureUnit}
              today={week.today}
              weather={weatherByDate.get(day.date)}
              weightUnit={weightUnit}
            />
          ))}
        </ul>
      </div>
    </section>
  );
}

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
import type { DistanceUnit } from "@/lib/fitness/distance";
import type { WeightUnit } from "@/lib/fitness/weight";
import type { TrainingWeekDay } from "@/lib/training-week/assemble";
import { cn } from "@/lib/utils";
import type { WeatherDay } from "@/lib/weather/client";
import { type WeatherKind, weatherKind } from "@/lib/weather/codes";
import { type TemperatureUnit } from "@/lib/weather/units";
import { PrivateCounter } from "./PrivateCounter";
import { weatherSummary } from "./weather-summary";
import {
  type TodayCard,
  type TodayLink,
  type TodaySession,
  todayCard,
} from "./today-summary";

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

export type TodayRowProps = {
  day: TrainingWeekDay;
  targetCaloriesKcal: number | null;
  targetProteinG: number | null;
  distanceUnit: DistanceUnit;
  weightUnit: WeightUnit;
  weatherDay?: WeatherDay;
  temperatureUnit: TemperatureUnit;
  /** Today's fluid and water buttons, when nutrition is set up. */
  fluid?: ReactNode;
};

const RECOVERY = "var(--macro-protein)";
const STRAIN = "var(--macro-calories)";
const SLEEP = "var(--macro-fiber)";
const FOOD = "var(--macro-calories)";
const PROTEIN = "var(--macro-protein)";

function TodayAnchor({
  link,
  className,
  children,
}: {
  link: TodayLink;
  className?: string;
  children: ReactNode;
}) {
  const shared = cn(
    "rounded-xl outline-none hover:bg-accent/60 focus-visible:ring-2 focus-visible:ring-ring",
    className
  );
  if (link.to === "/dashboard/fitness/workouts/$id") {
    return (
      <Link className={shared} params={link.params} to={link.to}>
        {children}
      </Link>
    );
  }
  if (link.to === "/dashboard/health") {
    return (
      <Link className={shared} search={link.search} to={link.to}>
        {children}
      </Link>
    );
  }
  if (link.to === "/dashboard/tasks") {
    return (
      <Link className={shared} search={link.search} to={link.to}>
        {children}
      </Link>
    );
  }
  return (
    <Link className={shared} to="/dashboard/fitness">
      {children}
    </Link>
  );
}

function headingDate(date: string): string {
  const [year, month, day] = date.split("-").map(Number);
  return new Date(year, month - 1, day).toLocaleDateString(undefined, {
    weekday: "long",
    month: "short",
    day: "numeric",
  });
}

export function TodayWeather({
  day,
  unit,
}: {
  day: WeatherDay | undefined;
  unit: TemperatureUnit;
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
      className="metric flex items-center gap-1.5 text-sm"
      data-testid="today-weather"
      title={summary.text}
    >
      <Icon
        aria-hidden="true"
        className="size-4 shrink-0 text-muted-foreground"
      />
      <span className="font-semibold text-foreground">
        {summary.high != null ? `${summary.high}°` : "–"}
      </span>
      <span className="text-muted-foreground">
        / {summary.low != null ? `${summary.low}°` : "–"}
      </span>
    </p>
  );
}

function Bar({
  ratio,
  color,
  thick = false,
}: {
  ratio: number;
  color: string;
  thick?: boolean;
}) {
  const height = thick ? "h-2" : "h-1.5";
  return (
    <div
      aria-hidden="true"
      className={cn(height, "overflow-hidden rounded-full bg-foreground/10")}
    >
      <div
        className={cn(height, "rounded-full")}
        style={{
          width: `${Math.max(0, Math.min(1, ratio)) * 100}%`,
          backgroundColor: color,
        }}
      />
    </div>
  );
}

function SessionChips({ sessions }: { sessions: TodaySession[] }) {
  return (
    <div className="flex w-full flex-wrap gap-1.5">
      {sessions.map((session) => (
        <TodayAnchor
          className="inline-flex w-fit rounded-md bg-muted px-2 py-1 text-foreground text-xs leading-4 hover:bg-accent"
          key={session.id}
          link={session.link}
        >
          {session.label}
        </TodayAnchor>
      ))}
    </div>
  );
}

function ratioOf(consumed: number, target: number | null): number {
  if (target && target > 0) {
    return Math.min(consumed / target, 1);
  }
  return consumed > 0 ? 1 : 0;
}

function Ring({
  ratio,
  color,
  label,
  value,
  caption,
  link,
}: {
  ratio: number;
  color: string;
  label: string;
  value: string;
  caption?: string;
  link: TodayLink;
}) {
  const radius = 28;
  const length = 2 * Math.PI * radius;
  const share = Math.max(0, Math.min(1, ratio));
  return (
    <TodayAnchor
      className="flex w-24 flex-col items-center gap-1 px-1 py-1 sm:w-36"
      link={link}
    >
      <span className="relative size-24 sm:size-32">
        <svg
          aria-hidden="true"
          className="size-full -rotate-90"
          viewBox="0 0 72 72"
        >
          <circle
            className="text-foreground/10"
            cx="36"
            cy="36"
            fill="none"
            r={radius}
            stroke="currentColor"
            strokeWidth="6"
          />
          <circle
            cx="36"
            cy="36"
            fill="none"
            r={radius}
            stroke={color}
            strokeDasharray={`${length * share} ${length}`}
            strokeLinecap="round"
            strokeWidth="6"
          />
        </svg>
        <span className="absolute inset-0 flex flex-col items-center justify-center px-2 text-center">
          <span className="metric font-semibold text-base leading-none sm:text-xl">
            {value}
          </span>
          {caption ? (
            <span className="metric mt-1 text-[10px] text-muted-foreground leading-none sm:text-xs">
              {caption}
            </span>
          ) : null}
        </span>
      </span>
      <span className="text-muted-foreground text-xs">{label}</span>
    </TodayAnchor>
  );
}

function MiniStat({
  label,
  value,
  color,
  link,
}: {
  label: string;
  value: string;
  color?: string;
  link: TodayLink;
}) {
  return (
    <TodayAnchor
      className="flex shrink-0 flex-col gap-0.5 px-1 py-1"
      link={link}
    >
      <span className="text-muted-foreground text-xs">{label}</span>
      <span
        className="metric font-semibold text-xl leading-none"
        style={color ? { color } : undefined}
      >
        {value}
      </span>
    </TodayAnchor>
  );
}

function Rings({ card }: { card: TodayCard }) {
  const rings: ReactNode[] = [];
  if (card.recovery != null && card.whoopLink) {
    rings.push(
      <Ring
        color={RECOVERY}
        key="recovery"
        label="Recovery"
        link={card.whoopLink}
        ratio={card.recovery / 100}
        value={`${Math.round(card.recovery)}%`}
      />
    );
  }
  if (card.food && card.food.status === "normal" && card.food.target != null) {
    rings.push(
      <Ring
        caption={`/ ${card.food.target.toLocaleString()} kcal`}
        color={FOOD}
        key="food"
        label="Food"
        link={card.food.link}
        ratio={ratioOf(card.food.eaten, card.food.target)}
        value={card.food.eaten.toLocaleString()}
      />
    );
  }
  if (card.tasks && card.tasksLink) {
    const total = card.tasks.completed + card.tasks.open;
    rings.push(
      <Ring
        caption="done"
        color="var(--foreground)"
        key="tasks"
        label="Tasks"
        link={card.tasksLink}
        ratio={total === 0 ? 0 : card.tasks.completed / total}
        value={`${card.tasks.completed}/${total}`}
      />
    );
  }

  const stats: ReactNode[] = [];
  if (card.strain && card.whoopLink) {
    stats.push(
      <MiniStat
        color={STRAIN}
        key="strain"
        label="Strain"
        link={card.whoopLink}
        value={card.strain}
      />
    );
  }
  if (card.sleep && card.whoopLink) {
    stats.push(
      <MiniStat
        color={SLEEP}
        key="sleep"
        label="Sleep"
        link={card.whoopLink}
        value={card.sleep}
      />
    );
  }
  if (card.steps && card.whoopLink) {
    stats.push(
      <MiniStat
        key="steps"
        label="Steps"
        link={card.whoopLink}
        value={card.steps}
      />
    );
  }
  if (card.burned != null && card.whoopLink) {
    stats.push(
      <MiniStat
        color={STRAIN}
        key="burned"
        label="Burned"
        link={card.whoopLink}
        value={`${card.burned.toLocaleString()} kcal`}
      />
    );
  }
  if (card.food && card.food.status !== "normal") {
    stats.push(
      <MiniStat
        key="fast"
        label="Food"
        link={card.food.link}
        value={card.food.status === "fasting" ? "Fasting" : "Incomplete"}
      />
    );
  }

  const showProtein =
    card.food != null &&
    (card.food.protein > 0 || card.food.proteinTarget != null);
  if (
    rings.length === 0 &&
    stats.length === 0 &&
    !showProtein &&
    card.sessions.length === 0
  ) {
    // Beside the streak and goals the card is as high as they are.
    return (
      <div className="hidden grow flex-col items-center justify-center gap-1 text-center text-sm @4xl:flex">
        <p className="font-medium">Nothing here yet today</p>
        <p className="text-muted-foreground">
          Food, workouts, recovery and tasks show up as the day goes on.
        </p>
      </div>
    );
  }

  return (
    <div
      className="flex grow flex-col justify-center gap-4"
      data-testid="today-rings"
    >
      <div
        className={cn(
          "flex flex-col gap-4",
          // The stats go under the rings when they don't fit beside them.
          stats.length > 0 &&
            "sm:flex-row sm:flex-wrap sm:items-center sm:gap-x-8"
        )}
      >
        {rings.length > 0 ? (
          <div
            className={cn(
              "flex shrink-0 flex-wrap items-start justify-center gap-2",
              stats.length > 0 && "sm:grow sm:justify-around"
            )}
          >
            {rings}
          </div>
        ) : null}
        {stats.length > 0 ? (
          <div className="grid w-full grid-cols-2 gap-x-4 gap-y-3 sm:flex sm:w-auto sm:grow-[3] sm:items-center sm:justify-between sm:gap-6">
            {stats}
          </div>
        ) : null}
      </div>
      {showProtein && card.food ? (
        <TodayAnchor
          className="flex w-full flex-col gap-1 px-1 py-1"
          link={card.food.link}
        >
          <div className="flex items-baseline justify-between gap-3 text-xs">
            <span className="text-muted-foreground">Protein</span>
            <span className="metric text-foreground">
              {card.food.proteinTarget != null
                ? `${card.food.protein.toLocaleString()} / ${card.food.proteinTarget.toLocaleString()}g`
                : `${card.food.protein.toLocaleString()}g`}
            </span>
          </div>
          <Bar
            color={PROTEIN}
            ratio={ratioOf(card.food.protein, card.food.proteinTarget)}
          />
        </TodayAnchor>
      ) : null}
      {card.sessions.length > 0 ? (
        <SessionChips sessions={card.sessions} />
      ) : null}
    </div>
  );
}

/**
 * Today's card: recovery, food, and tasks as rings, with the rest as
 * compact stats. It does not follow the week switcher.
 */
export function TodayRow({
  day,
  targetCaloriesKcal,
  targetProteinG,
  distanceUnit,
  weightUnit,
  weatherDay,
  temperatureUnit,
  fluid,
}: TodayRowProps) {
  const card = todayCard({
    day,
    targetCaloriesKcal,
    targetProteinG,
    distanceUnit,
    weightUnit,
  });
  const showWeather =
    weatherDay != null && weatherSummary(weatherDay, temperatureUnit) != null;

  return (
    <section
      aria-label="Today"
      className="surface-content flex min-w-0 flex-col gap-3 rounded-[1.25rem] px-4 py-3"
      data-date={day.date}
      data-testid="today-row"
    >
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0">
          <p
            className="text-muted-foreground text-sm"
            data-testid="today-label"
          >
            Today
          </p>
          <p className="text-foreground text-sm">{headingDate(day.date)}</p>
        </div>
        {showWeather ? (
          <TodayWeather day={weatherDay} unit={temperatureUnit} />
        ) : null}
      </div>
      <Rings card={card} />
      {fluid}
      {day.privateCounter ? (
        <PrivateCounter key={day.date} counter={day.privateCounter} />
      ) : null}
    </section>
  );
}

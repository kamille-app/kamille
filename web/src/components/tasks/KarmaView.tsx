import { LoadFailure } from "@/components/LoadFailure";
import { KarmaSkeleton } from "@/components/tasks/KarmaSkeleton";
import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { barY, defineChart, ruleY } from "@tanstack/charts";
import { Chart } from "@tanstack/charts/react";
import { scaleBand } from "@tanstack/charts/scales/band";
import { tooltip } from "@tanstack/charts/tooltip";
import {
  Flame,
  Minus,
  RefreshCw,
  TreePalm,
  TrendingDown,
  TrendingUp,
} from "lucide-react";
import { useMemo, useState } from "react";
import { toast } from "sonner";
import {
  analyticsChartClassName,
  axisTickLabels,
  seriesColor,
} from "@/components/analytics/charts/chart-style";
import { countYAxis } from "@/components/analytics/charts/count-axis";
import { AnalyticsTimeSeries } from "@/components/analytics/charts/time-series-chart";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import {
  type TaskView,
  taskKeys,
  tasksFetch,
  useTaskKarma,
} from "@/components/tasks/api";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import type {
  KarmaUpdate,
  ProductivityGoals,
  TodoistProductivityStats,
} from "@/integrations/todoist/productivity";
import { TASK_COLOR_HEX } from "@/lib/tasks/constants";
import {
  currentProgress,
  type GoalProgress,
  karmaLevel,
  karmaReasonText,
  karmaAxis,
  karmaSeries,
  projectShares,
  shortDate,
  shortWeekday,
  streakText,
  WEEKDAYS,
  weekRange,
} from "@/lib/tasks/karma-view";
import type { KarmaProject, TaskKarmaPage } from "@/lib/tasks/types";
import { cn } from "@/lib/utils";

type Connected = Extract<TaskKarmaPage, { connected: true }>;

const number = (value: number) => value.toLocaleString("en-US");

/**
 * Karma and goals, like Todoist's Productivity view: the karma level and
 * its trend, today and this week against the goals, streaks, completed
 * tasks by day and week, the karma graph, and why karma last changed.
 * Everything comes from Todoist; goals are edited from the title's Goals
 * button and saved there.
 */
export function KarmaView({
  onNavigate,
}: {
  onNavigate: (view: TaskView) => void;
}) {
  const karma = useTaskKarma();
  if (karma.isPending) {
    return <KarmaSkeleton />;
  }
  if (!karma.data) {
    return (
      <LoadFailure onRetry={karma.refetch}>
        Couldn't load your karma.
      </LoadFailure>
    );
  }
  const page = karma.data;
  if (!page.connected) {
    return <NotConnected />;
  }
  if (!page.stats) {
    return (
      <div className="flex flex-col gap-3">
        {page.notice ? <Notice text={page.notice} /> : null}
        <p className="text-muted-foreground text-sm">
          Kamille hasn't been able to read your karma from Todoist yet.
        </p>
        <RefreshButton />
      </div>
    );
  }
  return <KarmaBody onNavigate={onNavigate} page={page} stats={page.stats} />;
}

function KarmaBody({
  page,
  stats,
  onNavigate,
}: {
  page: Connected;
  stats: TodoistProductivityStats;
  onNavigate: (view: TaskView) => void;
}) {
  const { goals } = stats;
  const progress = currentProgress(stats);
  return (
    <div className="flex flex-col gap-4">
      {page.notice ? <Notice text={page.notice} /> : null}
      {goals.vacationMode ? (
        <div className="flex items-center gap-2 text-muted-foreground text-sm">
          <TreePalm aria-hidden="true" className="size-4" />
          Vacation mode is on, so your streaks are paused.
        </div>
      ) : null}
      <div className="grid gap-4 lg:grid-cols-[minmax(0,1.1fr)_minmax(0,1fr)]">
        <KarmaCard stats={stats} />
        <GoalTiles goals={goals} progress={progress} />
      </div>
      <div className="grid gap-4 lg:grid-cols-2">
        <DaysCard
          onNavigate={onNavigate}
          projects={page.projects}
          stats={stats}
        />
        <WeeksCard stats={stats} />
      </div>
      {goals.karmaDisabled ? null : (
        <KarmaGraphCard history={page.history} stats={stats} />
      )}
      {goals.karmaDisabled || stats.karmaUpdates.length === 0 ? null : (
        <KarmaChangesCard updates={stats.karmaUpdates} />
      )}
      <p className="flex flex-wrap items-center gap-x-2 gap-y-1 text-muted-foreground text-xs">
        <span>
          {number(stats.completedCount)}{" "}
          {stats.completedCount === 1 ? "task" : "tasks"} completed in all.
        </span>
        {page.fetchedAt ? (
          <span>
            From Todoist, read <TimeAgo date={page.fetchedAt} />.
          </span>
        ) : null}
        <RefreshButton compact />
      </p>
    </div>
  );
}

function NotConnected() {
  return (
    <div className="surface-content flex flex-col items-start gap-4 rounded-[1.25rem] p-6 sm:flex-row sm:items-center">
      <ServiceLogo slug="todoist" />
      <div className="min-w-0 flex-1 space-y-1">
        <h2 className="font-semibold text-lg">Connect Todoist</h2>
        <p className="text-muted-foreground text-sm">
          See your Todoist karma, daily and weekly goals, streaks and completed
          tasks here.
        </p>
      </div>
      <Button asChild>
        <Link hash="todoist" to="/dashboard/integrations">
          Go to Integrations
        </Link>
      </Button>
    </div>
  );
}

function Notice({ text }: { text: string }) {
  return (
    <p className="rounded-xl border border-amber-500/30 bg-amber-500/10 px-3 py-2 text-sm text-warning">
      {text}
    </p>
  );
}

function RefreshButton({ compact = false }: { compact?: boolean }) {
  const queryClient = useQueryClient();
  const [busy, setBusy] = useState(false);
  const refresh = async () => {
    setBusy(true);
    try {
      const page = await tasksFetch<TaskKarmaPage>(
        "/api/tasks/karma?refresh=1"
      );
      queryClient.setQueryData(taskKeys.karma, page);
    } catch {
      toast.error("Couldn't read your karma from Todoist");
    } finally {
      setBusy(false);
    }
  };
  return (
    <Button
      className={cn(compact && "h-6 px-1.5 text-xs")}
      disabled={busy}
      onClick={refresh}
      size="sm"
      variant={compact ? "ghost" : "outline"}
    >
      <RefreshCw
        aria-hidden="true"
        className={cn("size-3.5", busy && "animate-spin")}
      />
      {busy ? "Reading…" : "Read again"}
    </Button>
  );
}

function TrendBadge({ stats }: { stats: TodoistProductivityStats }) {
  const change = stats.karmaLastUpdate;
  const Icon =
    stats.karmaTrend === "up"
      ? TrendingUp
      : stats.karmaTrend === "down"
        ? TrendingDown
        : Minus;
  return (
    <span
      className={cn(
        "inline-flex items-center gap-1 rounded-full px-2 py-0.5 font-medium text-xs",
        stats.karmaTrend === "up" && "bg-green-500/15 text-success",
        stats.karmaTrend === "down" && "bg-red-500/15 text-destructive",
        stats.karmaTrend === "none" && "bg-muted text-muted-foreground"
      )}
    >
      <Icon aria-hidden="true" className="size-3.5" />
      {stats.karmaTrend === "up"
        ? "Trending up"
        : stats.karmaTrend === "down"
          ? "Trending down"
          : "Steady"}
      {change !== 0 ? (
        <span className="tabular-nums">
          {" "}
          ({change > 0 ? "+" : "−"}
          {number(Math.abs(change))})
        </span>
      ) : null}
    </span>
  );
}

function KarmaCard({ stats }: { stats: TodoistProductivityStats }) {
  if (stats.goals.karmaDisabled) {
    return (
      <Card tone="hero">
        <CardHeader>
          <CardTitle>Karma is off</CardTitle>
          <CardDescription>
            Turn it back on from Goals to earn karma for finishing tasks and
            meeting your goals.
          </CardDescription>
        </CardHeader>
      </Card>
    );
  }
  const level = karmaLevel(stats.karma);
  return (
    <Card tone="hero">
      <CardHeader className="pb-2">
        <CardDescription>Karma</CardDescription>
        <div className="flex flex-wrap items-baseline gap-x-3 gap-y-1">
          <CardTitle className="metric font-semibold text-4xl tabular-nums tracking-tight">
            {number(stats.karma)}
          </CardTitle>
          <TrendBadge stats={stats} />
        </div>
      </CardHeader>
      <CardContent className="space-y-2">
        <div className="flex items-baseline justify-between gap-2 text-sm">
          <span className="font-medium">{level.name}</span>
          {level.next ? (
            <span className="text-muted-foreground text-xs tabular-nums">
              {number(level.next.min - stats.karma)} to {level.next.name}
            </span>
          ) : (
            <span className="text-muted-foreground text-xs">Top level</span>
          )}
        </div>
        <div
          aria-label={
            level.next
              ? `${Math.round(level.progress * 100)}% of the way to ${level.next.name}`
              : "Top level reached"
          }
          aria-valuemax={100}
          aria-valuemin={0}
          aria-valuenow={Math.round(level.progress * 100)}
          className="h-2 overflow-hidden rounded-full bg-muted"
          role="progressbar"
        >
          <div
            className="h-full rounded-full bg-primary transition-[width]"
            style={{ width: `${level.progress * 100}%` }}
          />
        </div>
      </CardContent>
    </Card>
  );
}

function ProgressRing({ progress }: { progress: GoalProgress }) {
  const radius = 15;
  const circumference = 2 * Math.PI * radius;
  return (
    <svg
      aria-hidden="true"
      className="size-10 shrink-0 -rotate-90"
      viewBox="0 0 36 36"
    >
      <circle
        className="stroke-muted"
        cx="18"
        cy="18"
        fill="none"
        r={radius}
        strokeWidth="4"
      />
      <circle
        className={cn(
          progress.met
            ? "stroke-green-600 dark:stroke-green-400"
            : "stroke-primary"
        )}
        cx="18"
        cy="18"
        fill="none"
        r={radius}
        strokeDasharray={`${progress.ratio * circumference} ${circumference}`}
        strokeLinecap="round"
        strokeWidth="4"
      />
    </svg>
  );
}

function GoalTile({
  label,
  progress,
  unit,
}: {
  label: string;
  progress: GoalProgress;
  unit: "day" | "week";
}) {
  return (
    <div className="surface-content flex items-center gap-3 rounded-2xl px-3 py-2.5">
      <ProgressRing progress={progress} />
      <dl className="min-w-0">
        <dt className="text-muted-foreground text-xs">{label}</dt>
        <dd className="metric font-semibold text-2xl tabular-nums">
          {number(progress.done)}
          {progress.goal > 0 ? (
            <span className="font-normal text-base text-muted-foreground">
              {" "}
              / {number(progress.goal)}
            </span>
          ) : null}
        </dd>
        <dd className="text-muted-foreground text-xs">
          {progress.goal === 0
            ? `No ${unit === "day" ? "daily" : "weekly"} goal`
            : progress.met
              ? "Goal reached"
              : `${number(progress.goal - progress.done)} to go`}
        </dd>
      </dl>
    </div>
  );
}

function StreakTile({
  label,
  current,
  best,
  unit,
}: {
  label: string;
  current: number;
  best: number;
  unit: "day" | "week";
}) {
  return (
    <dl className="surface-content rounded-2xl px-3 py-2.5">
      <dt className="flex items-center gap-1 text-muted-foreground text-xs">
        <Flame
          aria-hidden="true"
          className={cn("size-3.5", current > 0 && "text-warning")}
        />
        {label}
      </dt>
      <dd className="metric font-semibold text-2xl tabular-nums">
        {streakText(current, unit)}
      </dd>
      <dd className="text-muted-foreground text-xs">
        Longest {streakText(best, unit)}
      </dd>
    </dl>
  );
}

function GoalTiles({
  goals,
  progress,
}: {
  goals: ProductivityGoals;
  progress: ReturnType<typeof currentProgress>;
}) {
  return (
    <div className="grid grid-cols-2 gap-3">
      <GoalTile label="Today" progress={progress.today} unit="day" />
      <GoalTile label="This week" progress={progress.week} unit="week" />
      <StreakTile
        best={goals.maxDailyStreak.count}
        current={goals.currentDailyStreak.count}
        label="Daily streak"
        unit="day"
      />
      <StreakTile
        best={goals.maxWeeklyStreak.count}
        current={goals.currentWeeklyStreak.count}
        label="Weekly streak"
        unit="week"
      />
    </div>
  );
}

/** Bars of completed tasks with the goal as a dashed line. */
function GoalBars({
  rows,
  goal,
  ariaLabel,
  xLabel,
}: {
  rows: { key: string; label: string; completed: number }[];
  goal: number;
  ariaLabel: string;
  xLabel: string;
}) {
  const definition = useMemo(() => {
    const labels = new Map(rows.map((row) => [row.key, row.label]));
    const bars = barY(rows, {
      x: "key",
      y: "completed",
      fill: seriesColor,
      radius: { end: 3 },
    });
    return defineChart({
      marks:
        goal > 0
          ? [
              bars,
              ruleY([goal], {
                stroke: "var(--muted-foreground)",
                strokeWidth: 1.5,
                strokeDasharray: "4 3",
              }),
            ]
          : [bars],
      scales: {
        x: {
          scale: () => scaleBand<string>().padding(0.3),
          axis: {
            tickLabels: axisTickLabels,
            ticks: { format: (value: string) => labels.get(value) ?? value },
          },
        },
        y: countYAxis([...rows.map((row) => row.completed), goal]),
      },
      tooltip: {
        use: tooltip,
        items: [
          {
            channel: "x",
            label: xLabel,
            text: (point) =>
              labels.get(String(point.xValue)) ?? String(point.xValue),
          },
          { channel: "y", label: "Completed" },
        ],
      },
    });
  }, [goal, rows, xLabel]);
  return (
    <Chart
      ariaLabel={ariaLabel}
      className={analyticsChartClassName}
      definition={definition}
      height={200}
    />
  );
}

function projectColor(project: KarmaProject): string | null {
  return project.color ? TASK_COLOR_HEX[project.color] : null;
}

function DaysCard({
  stats,
  projects,
  onNavigate,
}: {
  stats: TodoistProductivityStats;
  projects: KarmaProject[];
  onNavigate: (view: TaskView) => void;
}) {
  const rows = stats.days.map((day) => ({
    key: day.date,
    label: shortWeekday(day.date),
    completed: day.completed,
  }));
  const total = rows.reduce((sum, row) => sum + row.completed, 0);
  const shares = projectShares(stats.days, projects, projectColor);
  const linked = new Map(
    projects.map((project) => [project.remoteProjectId, project.projectId])
  );
  const { dailyGoal, daysOff } = stats.goals;
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>Last 7 days</CardTitle>
        <CardDescription>
          {number(total)} completed
          {dailyGoal > 0 ? `, goal ${number(dailyGoal)} a day` : ""}
          {daysOff.length > 0
            ? `, ${daysOff
                .map(
                  (weekday) =>
                    WEEKDAYS.find((day) => day.value === weekday)?.short
                )
                .join(" and ")} off`
            : ""}
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-4">
        {rows.length > 0 ? (
          <GoalBars
            ariaLabel={`Tasks completed each of the last ${rows.length} days, ${number(total)} in all`}
            goal={dailyGoal}
            rows={rows}
            xLabel="Day"
          />
        ) : (
          <p className="text-muted-foreground text-sm">
            No completed tasks in the last 7 days.
          </p>
        )}
        {shares.length > 0 ? (
          <ul aria-label="Completed by project" className="grid gap-1 text-sm">
            {shares.slice(0, 6).map((share) => {
              const projectId = linked.get(share.key) ?? null;
              const content = (
                <>
                  <span
                    aria-hidden="true"
                    className="size-2.5 shrink-0 rounded-full bg-muted-foreground/40"
                    style={
                      share.color ? { backgroundColor: share.color } : undefined
                    }
                  />
                  <span className="min-w-0 flex-1 truncate">{share.name}</span>
                  <span className="text-muted-foreground tabular-nums">
                    {number(share.completed)}
                  </span>
                </>
              );
              return (
                <li key={share.key}>
                  {projectId ? (
                    <button
                      className="flex w-full items-center gap-2 rounded-md px-1.5 py-0.5 text-left hover:bg-accent"
                      onClick={() => onNavigate({ kind: "project", projectId })}
                      type="button"
                    >
                      {content}
                    </button>
                  ) : (
                    <div className="flex items-center gap-2 px-1.5 py-0.5">
                      {content}
                    </div>
                  )}
                </li>
              );
            })}
          </ul>
        ) : null}
      </CardContent>
    </Card>
  );
}

function WeeksCard({ stats }: { stats: TodoistProductivityStats }) {
  const rows = stats.weeks.map((week) => ({
    key: week.from,
    label: shortDate(week.from),
    completed: week.completed,
  }));
  const ranges = new Map(stats.weeks.map((week) => [week.from, week]));
  const { weeklyGoal } = stats.goals;
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>Last {rows.length || 4} weeks</CardTitle>
        <CardDescription>
          {weeklyGoal > 0
            ? `Goal ${number(weeklyGoal)} a week`
            : "No weekly goal set"}
        </CardDescription>
      </CardHeader>
      <CardContent className="space-y-3">
        {rows.length > 0 ? (
          <GoalBars
            ariaLabel={`Tasks completed in each of the last ${rows.length} weeks`}
            goal={weeklyGoal}
            rows={rows}
            xLabel="Week of"
          />
        ) : (
          <p className="text-muted-foreground text-sm">No weeks yet.</p>
        )}
        <ul className="grid gap-1 text-sm">
          {[...rows].reverse().map((row) => {
            const week = ranges.get(row.key);
            const met = weeklyGoal > 0 && row.completed >= weeklyGoal;
            return (
              <li className="flex items-center gap-2 px-1.5" key={row.key}>
                <span className="min-w-0 flex-1 text-muted-foreground">
                  {week ? weekRange(week) : row.label}
                </span>
                {met ? (
                  <Badge
                    className="h-5 px-1.5 text-[0.7rem]"
                    variant="secondary"
                  >
                    Goal reached
                  </Badge>
                ) : null}
                <span className="tabular-nums">{number(row.completed)}</span>
              </li>
            );
          })}
        </ul>
      </CardContent>
    </Card>
  );
}

function KarmaGraphCard({
  history,
  stats,
}: {
  history: Connected["history"];
  stats: TodoistProductivityStats;
}) {
  const series = karmaSeries(history, stats);
  const rows = useMemo(
    () => series.map((point) => ({ x: shortDate(point.date), y: point.karma })),
    [series]
  );
  // Karma moves a little each day on a large total; start the axis near
  // the lowest value so the change shows.
  const yDomain = karmaAxis(series.map((point) => point.karma));
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>Karma over time</CardTitle>
        <CardDescription>
          {series.length > 1
            ? `Since ${shortDate(series[0].date)}`
            : "The graph fills in as Kamille reads your karma each day."}
        </CardDescription>
      </CardHeader>
      {series.length > 1 ? (
        <CardContent>
          <AnalyticsTimeSeries
            ariaLabel={`Karma by day from ${shortDate(series[0].date)} to ${shortDate(series.at(-1)?.date ?? series[0].date)}`}
            rows={rows}
            variant="area"
            yDomain={yDomain}
            yLabel="Karma"
          />
        </CardContent>
      ) : null}
    </Card>
  );
}

/** "Dec 22, 2:05 PM" in the browser's own time. */
function changeTime(at: string): string {
  return new Date(at).toLocaleString("en-US", {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
}

function KarmaChangesCard({ updates }: { updates: KarmaUpdate[] }) {
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>Recent karma changes</CardTitle>
      </CardHeader>
      <CardContent>
        <ul className="divide-y">
          {updates.slice(0, 10).map((update, index) => {
            const gained = karmaReasonText(update.gainReasons);
            const lost = karmaReasonText(update.lossReasons);
            return (
              <li
                className="grid gap-0.5 py-2 text-sm sm:grid-cols-[9.5rem_minmax(0,1fr)_auto] sm:items-baseline sm:gap-x-3"
                key={`${update.at ?? "unknown"}-${index}`}
              >
                <span className="text-muted-foreground text-xs sm:row-start-1">
                  {update.at ? changeTime(update.at) : "Recently"}
                </span>
                <span className="min-w-0 sm:col-start-2 sm:row-start-1">
                  {[gained, lost].filter(Boolean).join("; ") || "Karma updated"}
                </span>
                <span className="flex gap-2 tabular-nums sm:col-start-3 sm:row-start-1 sm:justify-end">
                  {update.gained > 0 ? (
                    <span className="text-success">
                      +{number(update.gained)}
                    </span>
                  ) : null}
                  {update.lost > 0 ? (
                    <span className="text-destructive">
                      −{number(update.lost)}
                    </span>
                  ) : null}
                  <span className="text-muted-foreground">
                    = {number(update.newKarma)}
                  </span>
                </span>
              </li>
            );
          })}
        </ul>
      </CardContent>
    </Card>
  );
}

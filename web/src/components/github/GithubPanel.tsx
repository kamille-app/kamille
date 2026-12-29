import { GithubPanelSkeleton } from "@/components/github/GithubPanelSkeleton";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { barY, defineChart } from "@tanstack/charts";
import { Chart } from "@tanstack/charts/react";
import { scaleBand } from "@tanstack/charts/scales/band";
import { tooltip } from "@tanstack/charts/tooltip";
import {
  ExternalLink,
  GitPullRequest,
  GitMerge,
  GitPullRequestClosed,
  Loader2,
  Lock,
} from "lucide-react";
import { useEffect, useMemo, useState } from "react";
import { toast } from "sonner";
import { startSync } from "@/components/integrations/start-sync";
import {
  analyticsChartClassName,
  axisTickLabels,
  seriesColor,
} from "@/components/analytics/charts/chart-style";
import { countYAxis } from "@/components/analytics/charts/count-axis";
import {
  calendarWeeks,
  dailyBars,
  monthName,
  plural,
  quarterLabel,
  shortDay,
  type CalendarCell,
} from "@/components/github/github-view";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import {
  Card,
  CardContent,
  CardDescription,
  CardHeader,
  CardTitle,
} from "@/components/ui/card";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { ToggleGroup, ToggleGroupItem } from "@/components/ui/toggle-group";
import type {
  GithubCounts,
  GithubSummary,
} from "@/integrations/github/summary";
import { useScrollFocus } from "@/hooks/use-scroll-focus";
import { cn } from "@/lib/utils";

type Connected = Extract<GithubSummary, { connected: true }>;
type Period = "week" | "month" | "year";

export const githubKeys = {
  all: ["github"] as const,
  activity: ["github", "activity"] as const,
};

const PERIOD_LABEL: Record<Period, string> = {
  week: "This week",
  month: "This month",
  year: "This year",
};

async function loadActivity(): Promise<GithubSummary> {
  const response = await fetch("/api/integrations/github/activity");
  if (!response.ok) {
    throw new Error("Failed to load GitHub activity");
  }
  return response.json();
}

export function GithubPanel() {
  const { data, isLoading, error } = useQuery<GithubSummary>({
    queryKey: githubKeys.activity,
    queryFn: loadActivity,
    // While the history comes in, show it filling up.
    refetchInterval: (query) => {
      const value = query.state.data;
      return value &&
        "connected" in value &&
        value.connected &&
        (value.sync.phase === "backfilling" || value.sync.running)
        ? 20_000
        : false;
    },
  });

  if (isLoading) {
    return <GithubPanelSkeleton />;
  }
  if (error || !data) {
    return (
      <p className="text-destructive text-sm">
        Couldn't load GitHub activity. Try again.
      </p>
    );
  }
  if (!data.configured) {
    return (
      <p className="text-muted-foreground text-sm">
        GitHub isn't available on this server yet.
      </p>
    );
  }
  if (!data.connected) {
    return <NotConnected />;
  }
  return <ConnectedPanel data={data} />;
}

function NotConnected() {
  return (
    <div className="surface-content flex flex-col items-start gap-4 rounded-[1.25rem] p-6 sm:flex-row sm:items-center">
      <ServiceLogo slug="github" />
      <div className="min-w-0 flex-1 space-y-1">
        <h2 className="font-semibold text-lg">Connect GitHub</h2>
        <p className="text-muted-foreground text-sm">
          See your commits, pull requests, reviews and comments per day, back to
          when you joined GitHub, including private repositories you choose.
          Friends can see totals; repository names stay with you.
        </p>
      </div>
      <Button asChild>
        <Link hash="github" to="/dashboard/integrations">
          Go to Integrations
        </Link>
      </Button>
    </div>
  );
}

function syncLine(
  data: Connected
): { text: string; tone: "muted" | "warn" | "error" } | null {
  const { sync } = data;
  if (sync.phase === "needs_reconnect") {
    return {
      text: "GitHub stopped accepting Kamille's sign-in. Reconnect it on Integrations.",
      tone: "error",
    };
  }
  if (sync.phase === "error") {
    return { text: sync.message ?? "The last sync failed.", tone: "error" };
  }
  if (sync.phase === "rate_limited") {
    return {
      text: sync.message ?? "GitHub asked Kamille to slow down for a while.",
      tone: "warn",
    };
  }
  if (sync.phase === "backfilling") {
    return {
      text: sync.reachedQuarter
        ? `Importing your history: now at ${quarterLabel(sync.reachedQuarter)}${
            sync.accountCreatedAt
              ? `, back to ${sync.accountCreatedAt.slice(0, 4)}`
              : ""
          }.`
        : "Importing your pull requests, issues and comments.",
      tone: "muted",
    };
  }
  return null;
}

function ConnectedPanel({ data }: { data: Connected }) {
  const queryClient = useQueryClient();
  const [period, setPeriod] = useState<Period>("week");
  const sync = useMutation({
    mutationFn: () => startSync("github"),
    onSuccess: async ({ finished, description, complete }) => {
      if (complete) {
        toast.success("GitHub is up to date");
      } else if (complete === undefined && finished) {
        toast.success("GitHub sync completed", { description });
      } else {
        toast.success("GitHub sync started", {
          description: "The rest continues in the background.",
        });
      }
      await queryClient.invalidateQueries({ queryKey: githubKeys.all });
      await queryClient.invalidateQueries({
        queryKey: ["integrations", "accounts"],
      });
    },
    onError: (syncError) => {
      toast.error("GitHub sync failed", {
        description:
          syncError instanceof Error ? syncError.message : "Sync failed",
      });
    },
  });
  const share = useMutation({
    mutationFn: async (enabled: boolean) => {
      const response = await fetch("/api/integrations/github/sharing", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ enabled }),
      });
      const body = (await response.json().catch(() => ({}))) as {
        error?: string;
        shareTotals?: boolean;
      };
      if (!response.ok) {
        throw new Error(body.error || "Could not save the setting");
      }
      return body;
    },
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: githubKeys.all });
    },
    onError: (shareError) => {
      toast.error("Could not save GitHub sharing", {
        description:
          shareError instanceof Error
            ? shareError.message
            : "Could not save the setting",
      });
    },
  });
  const status = syncLine(data);
  const counts = data.totals[period];
  const shareOn = share.isPending
    ? Boolean(share.variables)
    : data.shareTotals !== false;

  return (
    <div className="flex min-w-0 flex-col gap-6">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
        <div className="min-w-0 space-y-1">
          <p className="text-sm">
            {data.login ? (
              <a
                className="font-medium underline-offset-4 hover:underline"
                href={`https://github.com/${data.login}`}
                rel="noreferrer"
                target="_blank"
              >
                @{data.login}
              </a>
            ) : (
              "GitHub"
            )}
            <span className="text-muted-foreground">
              {" · "}
              {data.sync.running ? (
                "Syncing now"
              ) : data.lastSyncedAt ? (
                <>
                  Synced <TimeAgo date={data.lastSyncedAt} fallback="never" />
                </>
              ) : (
                "Not synced yet"
              )}
            </span>
          </p>
          {status ? (
            <p
              className={cn(
                "text-sm",
                status.tone === "muted" && "text-muted-foreground",
                status.tone === "warn" && "text-warning",
                status.tone === "error" && "text-destructive"
              )}
              role={status.tone === "muted" ? undefined : "status"}
            >
              {status.text}
            </p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            disabled={sync.isPending || data.status !== "connected"}
            onClick={() => sync.mutate()}
            size="sm"
            variant="outline"
          >
            {sync.isPending ? (
              <>
                <Loader2 className="mr-2 size-4 animate-spin" />
                Syncing…
              </>
            ) : (
              "Sync"
            )}
          </Button>
          <Button asChild size="sm" variant="outline">
            <a href={data.installUrl} rel="noreferrer" target="_blank">
              Choose repositories
              <ExternalLink aria-hidden className="ml-1 size-3.5" />
            </a>
          </Button>
        </div>
      </div>

      <div className="surface-content flex items-start justify-between gap-4 rounded-[1.25rem] p-4">
        <div className="space-y-1">
          <Label htmlFor="github-share-totals">
            Share my GitHub totals with friends
          </Label>
          <p className="text-muted-foreground text-sm">
            Friends see weekly totals on your profile and in the Feed.
            Repository names are never shown.
          </p>
          {share.isError ? (
            <p className="text-destructive text-sm" role="alert">
              Could not save the setting. Try again.
            </p>
          ) : null}
        </div>
        <Switch
          checked={shareOn}
          disabled={share.isPending}
          id="github-share-totals"
          onCheckedChange={(next) => share.mutate(next)}
        />
      </div>

      <section aria-labelledby="github-totals" className="flex flex-col gap-3">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <h2 className="font-semibold text-lg" id="github-totals">
            {PERIOD_LABEL[period]}
          </h2>
          <ToggleGroup
            aria-label="Period"
            onValueChange={(value) => {
              if (value === "week" || value === "month" || value === "year") {
                setPeriod(value);
              }
            }}
            size="sm"
            type="single"
            value={period}
            variant="outline"
          >
            <ToggleGroupItem value="week">Week</ToggleGroupItem>
            <ToggleGroupItem value="month">Month</ToggleGroupItem>
            <ToggleGroupItem value="year">Year</ToggleGroupItem>
          </ToggleGroup>
        </div>
        <Totals counts={counts} />
      </section>

      <ActivityCalendar data={data} />
      <DailyBars data={data} />

      <div className="grid min-w-0 gap-6 lg:grid-cols-2">
        <RepoSplit data={data} />
        <RecentPullRequests data={data} />
      </div>

      <YearHistory data={data} />

      <p className="text-muted-foreground text-xs">
        Commits are counted the way GitHub's profile counts them: on each
        repository's default branch, with an email on your account. Kamille
        reads repositories where its GitHub app is installed, and public ones.
        {data.restrictedCount > 0
          ? ` GitHub counts ${plural(data.restrictedCount, "more contribution", "more contributions")} in repositories Kamille can't read; choose repositories on GitHub to add them.`
          : ""}
      </p>
    </div>
  );
}

const TILES: Array<{ key: keyof GithubCounts; label: string; tone?: string }> =
  [
    { key: "commits", label: "Commits", tone: "text-[var(--chart-1)]" },
    { key: "prsOpened", label: "PRs opened" },
    { key: "prsMerged", label: "PRs merged", tone: "text-like" },
    { key: "prsClosed", label: "PRs closed" },
    { key: "reviews", label: "Reviews", tone: "text-success" },
    { key: "comments", label: "Comments" },
    { key: "issuesOpened", label: "Issues opened" },
  ];

function Totals({ counts }: { counts: GithubCounts }) {
  return (
    <dl className="grid grid-cols-2 gap-3 sm:grid-cols-4 xl:grid-cols-7">
      {TILES.map((tile) => (
        <div className="surface-content rounded-2xl px-3 py-2.5" key={tile.key}>
          <dt className="text-muted-foreground text-xs">{tile.label}</dt>
          <dd
            className={cn(
              "metric font-semibold text-2xl tabular-nums",
              tile.tone ?? "text-foreground"
            )}
          >
            {counts[tile.key].toLocaleString("en-US")}
          </dd>
        </div>
      ))}
    </dl>
  );
}

const LEVEL_CLASS: Record<CalendarCell["level"], string> = {
  0: "bg-muted",
  1: "bg-primary/25",
  2: "bg-primary/45",
  3: "bg-primary/70",
  4: "bg-primary",
};

function ActivityCalendar({ data }: { data: Connected }) {
  const weeks = useMemo(
    () => calendarWeeks(data.days, data.weekStart, data.today),
    [data.days, data.weekStart, data.today]
  );
  const total = weeks
    .flat()
    .reduce((sum, cell) => sum + (cell.future ? 0 : cell.total), 0);
  const activeDays = weeks.flat().filter((cell) => cell.total > 0).length;
  // On a narrow screen the grid scrolls: start at the latest weeks.
  const scroller = useScrollFocus<HTMLDivElement>();
  useEffect(() => {
    const element = scroller.current;
    if (element) {
      element.scrollLeft = element.scrollWidth;
    }
  }, [scroller, weeks]);
  return (
    <Card>
      <CardHeader>
        <CardTitle>Last 12 months</CardTitle>
        <CardDescription>
          {plural(total, "contribution", "contributions")} on{" "}
          {plural(activeDays, "day", "days")}
        </CardDescription>
      </CardHeader>
      <CardContent>
        <div
          aria-label={`Daily GitHub activity for the last 12 months: ${plural(total, "contribution", "contributions")} on ${plural(activeDays, "day", "days")}.`}
          className="overflow-x-auto rounded-sm pb-1 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring"
          ref={scroller}
          role="img"
        >
          <div className="inline-flex flex-col gap-1">
            <div
              aria-hidden
              className="flex gap-[3px] pl-0 text-[10px] text-muted-foreground"
            >
              {weeks.map((week, index) => {
                const first = week[0];
                const label =
                  first && (index === 0 || first.day.slice(8, 10) <= "07")
                    ? monthName(first.day)
                    : "";
                return (
                  <span
                    className="w-[11px] shrink-0 overflow-visible whitespace-nowrap"
                    key={first?.day ?? index}
                  >
                    {label}
                  </span>
                );
              })}
            </div>
            <div aria-hidden className="flex gap-[3px]">
              {weeks.map((week) => (
                <div className="flex flex-col gap-[3px]" key={week[0]?.day}>
                  {week.map((cell) => (
                    <span
                      className={cn(
                        "size-[11px] rounded-[2px]",
                        cell.future ? "bg-transparent" : LEVEL_CLASS[cell.level]
                      )}
                      key={cell.day}
                      title={
                        cell.future
                          ? undefined
                          : `${shortDay(cell.day, true)}: ${plural(cell.total, "contribution", "contributions")}`
                      }
                    />
                  ))}
                </div>
              ))}
            </div>
          </div>
        </div>
        <div
          aria-hidden
          className="mt-3 flex items-center gap-1 text-muted-foreground text-xs"
        >
          <span className="mr-1">Less</span>
          {([0, 1, 2, 3, 4] as const).map((level) => (
            <span
              className={cn("size-[11px] rounded-[2px]", LEVEL_CLASS[level])}
              key={level}
            />
          ))}
          <span className="ml-1">More</span>
        </div>
      </CardContent>
    </Card>
  );
}

function DailyBars({ data }: { data: Connected }) {
  const rows = useMemo(
    () => dailyBars(data.days, data.today, 30),
    [data.days, data.today]
  );
  const tickValues = rows
    .filter((_, index) => index % 7 === 0 || index === rows.length - 1)
    .map((row) => row.day);
  const definition = useMemo(
    () =>
      defineChart({
        marks: [
          barY(rows, {
            x: "day",
            y: "total",
            fill: seriesColor,
            radius: { end: 3 },
          }),
        ],
        scales: {
          x: {
            scale: () => scaleBand<string>().padding(0.25),
            axis: {
              tickLabels: axisTickLabels,
              ticks: {
                values: tickValues,
                format: (value: string) => shortDay(value),
              },
            },
          },
          y: countYAxis(rows.map((row) => row.total)),
        },
        tooltip: {
          use: tooltip,
          items: [
            {
              channel: "x",
              label: "Day",
              text: (point) => shortDay(String(point.xValue), true),
            },
            { channel: "y", label: "Contributions" },
          ],
        },
      }),
    [rows, tickValues]
  );
  const total = rows.reduce((sum, row) => sum + row.total, 0);
  return (
    <Card>
      <CardHeader>
        <CardTitle>Daily activity</CardTitle>
        <CardDescription>
          Last 30 days: {plural(total, "contribution", "contributions")}
        </CardDescription>
      </CardHeader>
      <CardContent>
        <Chart
          ariaLabel={`Bar chart of GitHub contributions per day for the last 30 days, ${plural(total, "contribution", "contributions")} in all`}
          className={analyticsChartClassName}
          definition={definition}
          height={200}
        />
      </CardContent>
    </Card>
  );
}

function RepoSplit({ data }: { data: Connected }) {
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>Repositories</CardTitle>
        <CardDescription>
          This year, busiest first. Only you see these.
        </CardDescription>
      </CardHeader>
      <CardContent className="min-w-0">
        {data.repos.length === 0 ? (
          <p className="text-muted-foreground text-sm">
            No activity this year yet.
          </p>
        ) : (
          <Table>
            <TableHeader>
              <TableRow>
                <TableHead>Repository</TableHead>
                <TableHead className="text-right">Commits</TableHead>
                <TableHead className="text-right">PRs</TableHead>
                <TableHead className="hidden text-right sm:table-cell">
                  Reviews
                </TableHead>
                <TableHead className="hidden text-right 2xl:table-cell">
                  Comments
                </TableHead>
              </TableRow>
            </TableHeader>
            <TableBody>
              {data.repos.map((repo) => (
                <TableRow key={repo.name}>
                  <TableCell className="w-full max-w-0">
                    <span className="flex min-w-0 items-center gap-1.5">
                      {repo.isPrivate ? (
                        <Lock
                          aria-label="Private"
                          className="size-3.5 shrink-0 text-muted-foreground"
                        />
                      ) : null}
                      <span className="truncate" title={repo.name}>
                        {repo.name}
                      </span>
                    </span>
                  </TableCell>
                  <TableCell className="text-right tabular-nums">
                    {repo.commits.toLocaleString("en-US")}
                  </TableCell>
                  <TableCell className="text-right tabular-nums">
                    {repo.prsOpened.toLocaleString("en-US")}
                  </TableCell>
                  <TableCell className="hidden text-right tabular-nums sm:table-cell">
                    {repo.reviews.toLocaleString("en-US")}
                  </TableCell>
                  <TableCell className="hidden text-right tabular-nums 2xl:table-cell">
                    {repo.comments.toLocaleString("en-US")}
                  </TableCell>
                </TableRow>
              ))}
            </TableBody>
          </Table>
        )}
      </CardContent>
    </Card>
  );
}

function PrStateBadge({
  state,
  isDraft,
}: {
  state: "open" | "merged" | "closed";
  isDraft: boolean;
}) {
  if (state === "merged") {
    return (
      <Badge
        className="gap-1 border-transparent bg-violet-500/15 text-violet-700 dark:text-violet-300"
        variant="outline"
      >
        <GitMerge aria-hidden className="size-3" />
        Merged
      </Badge>
    );
  }
  if (state === "closed") {
    return (
      <Badge
        className="gap-1 border-transparent bg-red-500/10 text-destructive"
        variant="outline"
      >
        <GitPullRequestClosed aria-hidden className="size-3" />
        Closed
      </Badge>
    );
  }
  return (
    <Badge
      className={cn(
        "gap-1 border-transparent",
        isDraft
          ? "bg-muted text-muted-foreground"
          : "bg-emerald-500/15 text-success"
      )}
      variant="outline"
    >
      <GitPullRequest aria-hidden className="size-3" />
      {isDraft ? "Draft" : "Open"}
    </Badge>
  );
}

function RecentPullRequests({ data }: { data: Connected }) {
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>Recent pull requests</CardTitle>
        <CardDescription>The ones you opened most recently</CardDescription>
      </CardHeader>
      <CardContent className="min-w-0">
        {data.recentPullRequests.length === 0 ? (
          <p className="text-muted-foreground text-sm">No pull requests yet.</p>
        ) : (
          <ul className="flex flex-col divide-y divide-border/60">
            {data.recentPullRequests.map((pr) => (
              <li
                className="flex min-w-0 items-start gap-3 py-2.5 first:pt-0 last:pb-0"
                key={`${pr.repo}#${pr.number}`}
              >
                <div className="min-w-0 flex-1">
                  <a
                    className="line-clamp-2 break-words font-medium text-sm underline-offset-4 hover:underline"
                    href={pr.url}
                    rel="noreferrer"
                    target="_blank"
                  >
                    {pr.title || `Pull request #${pr.number}`}
                  </a>
                  <p className="truncate text-muted-foreground text-xs">
                    {pr.repo} #{pr.number} ·{" "}
                    {shortDay(
                      (pr.mergedAt ?? pr.closedAt ?? pr.openedAt).slice(0, 10),
                      true
                    )}
                  </p>
                </div>
                <PrStateBadge isDraft={pr.isDraft} state={pr.state} />
              </li>
            ))}
          </ul>
        )}
      </CardContent>
    </Card>
  );
}

function YearHistory({ data }: { data: Connected }) {
  if (data.years.length === 0) {
    return null;
  }
  return (
    <Card className="min-w-0">
      <CardHeader>
        <CardTitle>By year</CardTitle>
        <CardDescription>
          Everything Kamille has read since you joined GitHub
        </CardDescription>
      </CardHeader>
      <CardContent className="min-w-0">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Year</TableHead>
              <TableHead className="text-right">Commits</TableHead>
              <TableHead className="text-right">PRs</TableHead>
              <TableHead className="hidden text-right sm:table-cell">
                Merged
              </TableHead>
              <TableHead className="text-right">Reviews</TableHead>
              <TableHead className="hidden text-right sm:table-cell">
                Comments
              </TableHead>
              <TableHead className="hidden text-right sm:table-cell">
                Issues
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {data.years.map((year) => (
              <TableRow key={year.year}>
                <TableCell className="font-medium tabular-nums">
                  {year.year}
                </TableCell>
                <TableCell className="text-right tabular-nums">
                  {year.commits.toLocaleString("en-US")}
                </TableCell>
                <TableCell className="text-right tabular-nums">
                  {year.prsOpened.toLocaleString("en-US")}
                </TableCell>
                <TableCell className="hidden text-right tabular-nums sm:table-cell">
                  {year.prsMerged.toLocaleString("en-US")}
                </TableCell>
                <TableCell className="text-right tabular-nums">
                  {year.reviews.toLocaleString("en-US")}
                </TableCell>
                <TableCell className="hidden text-right tabular-nums sm:table-cell">
                  {year.comments.toLocaleString("en-US")}
                </TableCell>
                <TableCell className="hidden text-right tabular-nums sm:table-cell">
                  {year.issuesOpened.toLocaleString("en-US")}
                </TableCell>
              </TableRow>
            ))}
          </TableBody>
        </Table>
      </CardContent>
    </Card>
  );
}

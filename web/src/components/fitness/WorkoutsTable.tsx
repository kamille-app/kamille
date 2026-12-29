import { useQuery } from "@tanstack/react-query";
import { LoadFailure } from "@/components/LoadFailure";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Badge } from "@/components/ui/badge";
import { Skeleton } from "@/components/ui/skeleton";
import { useState } from "react";
import { Input } from "@/components/ui/input";
import { dayInWords } from "@/components/date-time/clock";
import {
  localToday,
  PastDatePicker,
} from "@/components/date-time/PastDatePicker";
import { Button } from "@/components/ui/button";
import { Link } from "@tanstack/react-router";
import { formatAppDate } from "@/lib/datetime";
import { type DistanceUnit, formatDistance } from "@/lib/fitness/distance";
import { type ElevationUnit, formatElevation } from "@/lib/fitness/elevation";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import { Calendar, Eye, X } from "lucide-react";
import { cn } from "@/lib/utils";
import { WhoopDayBadge } from "@/components/health/WhoopDayBadge";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import { WorkoutDialog } from "./WorkoutDialog";

type DateFilterFieldProps = {
  label: string;
  onChange: (value: Date | undefined) => void;
  value: Date | undefined;
};

/** The filter keeps UTC-midnight dates; the picker works in YYYY-MM-DD. */
function filterDay(value: Date): string {
  return value.toISOString().slice(0, 10);
}

function DateFilterField({ label, onChange, value }: DateFilterFieldProps) {
  const today = localToday();
  const day = value ? filterDay(value) : null;
  const words = day ? dayInWords(day, today) : null;
  return (
    <div className="relative w-full min-w-0 sm:w-44 sm:shrink-0">
      <PastDatePicker
        clearable
        onChange={(next) =>
          onChange(next ? new Date(`${next}T00:00:00Z`) : undefined)
        }
        title={`${label} date`}
        today={today}
        trigger={
          <button
            aria-label={words ? `${label} date: ${words}` : `${label} date`}
            className={cn(
              "field-control flex h-9 w-full min-w-0 items-center gap-2 px-3 text-left text-sm outline-none transition-[color,box-shadow] focus-visible:border-ring focus-visible:ring-[3px] focus-visible:ring-ring/50",
              value && "pr-9"
            )}
            data-day={day ?? ""}
            type="button"
          >
            <Calendar
              aria-hidden="true"
              className="size-4 shrink-0 text-muted-foreground"
            />
            <span
              className={cn(
                "truncate",
                value ? "text-foreground" : "text-muted-foreground"
              )}
            >
              {words ?? label}
            </span>
          </button>
        }
        value={day}
      />
      {value ? (
        <button
          aria-label={`Clear ${label} date`}
          className="-translate-y-1/2 absolute top-1/2 right-1 z-10 inline-flex size-7 items-center justify-center text-muted-foreground hover:text-foreground"
          onClick={() => onChange(undefined)}
          type="button"
        >
          <X className="size-3.5" />
        </button>
      ) : null}
    </div>
  );
}

type WorkoutItem = {
  id: string;
  title: string | null;
  notes: string | null;
  startTime: string | null;
  durationSec: number | null;
  volume: number | string | null; // Can be string from PostgreSQL numeric type
  setCount: number;
  providerSlug: string | null;
  sport: string;
  distanceM: number | null;
  elevationGainM: number | null;
  createdAt: string;
  whoop?: {
    recoveryScore: number | null;
    strain: number | null;
  } | null;
};

function formatDuration(durationSec: number | null): string {
  if (durationSec === null || durationSec === undefined) {
    return "-";
  }
  const hours = Math.floor(durationSec / 3600);
  const minutes = Math.floor((durationSec % 3600) / 60);
  const seconds = durationSec % 60;
  if (hours > 0) {
    return `${hours}h ${minutes}m`;
  }
  if (minutes > 0) {
    return `${minutes}m ${seconds}s`;
  }
  return `${seconds}s`;
}

function SourceBadge({ providerSlug }: { providerSlug: string | null }) {
  return providerSlug ? (
    <Badge variant="secondary">{providerSlug}</Badge>
  ) : (
    <Badge variant="outline">Manual</Badge>
  );
}

type ActivityListItemProps = {
  distanceUnit: DistanceUnit;
  elevationUnit: ElevationUnit;
  onQuickView: (id: string) => void;
  workout: WorkoutItem;
};

/**
 * One activity as a stacked row for phone widths, where the seven-column
 * table would run off the right edge. Shows the same fields as the table.
 */
function ActivityListItem({
  distanceUnit,
  elevationUnit,
  onQuickView,
  workout,
}: ActivityListItemProps) {
  const metrics = [
    formatDuration(workout.durationSec),
    workout.distanceM != null
      ? formatDistance(workout.distanceM, distanceUnit, 2)
      : null,
    workout.elevationGainM != null
      ? formatElevation(workout.elevationGainM, elevationUnit)
      : null,
  ].filter((value): value is string => value !== null && value !== "-");

  return (
    <li
      className="flex min-w-0 items-start gap-2 p-3"
      data-testid="activity-list-item"
    >
      <div className="min-w-0 flex-1 space-y-1.5">
        <div className="text-muted-foreground text-xs">
          {formatAppDate(workout.startTime) ?? "-"}
        </div>
        <Link
          className="block min-w-0 hover:underline"
          params={{ id: workout.id }}
          to="/dashboard/fitness/workouts/$id"
        >
          <div className="break-words font-medium">
            {workout.title || "Untitled"}
          </div>
          {workout.notes && (
            <div className="break-words text-muted-foreground text-sm">
              {workout.notes}
            </div>
          )}
        </Link>
        {metrics.length > 0 ? (
          <div className="text-sm tabular-nums">{metrics.join(" · ")}</div>
        ) : null}
        <div className="flex flex-wrap items-center gap-1.5">
          <Badge variant="outline">{workout.sport}</Badge>
          <SourceBadge providerSlug={workout.providerSlug} />
          {workout.whoop ? (
            <WhoopDayBadge
              recoveryScore={workout.whoop.recoveryScore}
              strain={workout.whoop.strain}
            />
          ) : null}
        </div>
      </div>
      <Button
        aria-label="Quick view workout"
        className="h-9 w-9 shrink-0"
        onClick={() => onQuickView(workout.id)}
        size="icon"
        variant="ghost"
      >
        <Eye className="h-4 w-4" />
      </Button>
    </li>
  );
}

type FitnessSummaryResponse = {
  items: WorkoutItem[];
  pagination: {
    page: number;
    limit: number;
    totalCount: number;
    totalPages: number;
    hasMore: boolean;
  };
  lastSyncedAt: Record<string, string | null>;
};

export function WorkoutsTable() {
  const [page, setPage] = useState(1);
  const [q, setQ] = useState("");
  const [source, setSource] = useState<"all" | "hevy" | "strava">("all");
  const [fromDate, setFromDate] = useState<Date | undefined>();
  const [toDate, setToDate] = useState<Date | undefined>();
  const [quickViewWorkoutId, setQuickViewWorkoutId] = useState<string | null>(
    null
  );
  const { data: preferences } = useFitnessPreferences();
  const distanceUnit = preferences?.fitnessDistanceUnit || "km";
  const elevationUnit = preferences?.fitnessElevationUnit || "m";

  const { data, isLoading, error, refetch } = useQuery<FitnessSummaryResponse>({
    queryKey: ["fitness", "summary", page, q, source, fromDate, toDate],
    queryFn: async () => {
      const params = new URLSearchParams({
        page: page.toString(),
        limit: "20",
      });

      if (q) {
        params.set("q", q);
      }
      if (source === "hevy") {
        params.set("source", "hevy");
      } else if (source === "strava") {
        params.set("source", "strava");
      }
      if (fromDate) {
        params.set("from", fromDate.toISOString());
      }
      if (toDate) {
        params.set("to", toDate.toISOString());
      }
      params.set("tz", readBrowserTimeZone());

      const response = await fetch(`/api/fitness/summary?${params}`);
      if (!response.ok) {
        throw new Error("Failed to fetch workouts");
      }
      return response.json();
    },
  });

  if (isLoading) {
    return (
      <div className="space-y-4">
        <Skeleton className="h-10 w-full" />
        <Skeleton className="h-64 w-full" />
      </div>
    );
  }

  if (error && !data) {
    return (
      <LoadFailure onRetry={refetch}>
        Couldn't load your activities.
      </LoadFailure>
    );
  }

  const items = data?.items ?? [];
  const showDistance = items.some((item) => item.distanceM != null);
  const showElevation = items.some((item) => item.elevationGainM != null);
  const columnCount = 5 + (showDistance ? 1 : 0) + (showElevation ? 1 : 0);

  return (
    <div className="min-w-0 space-y-4">
      {/* Filters */}
      <div
        className="flex flex-col gap-3 sm:flex-row sm:flex-wrap sm:items-center sm:gap-3 xl:flex-nowrap"
        data-testid="activities-filters"
      >
        <Input
          aria-label="Search activities"
          className="w-full sm:min-w-48 sm:flex-1"
          onChange={(e) => {
            setQ(e.target.value);
            setPage(1);
          }}
          placeholder="Search activities..."
          value={q}
        />
        <div className="grid w-full grid-cols-3 gap-2 sm:flex sm:w-auto sm:shrink-0">
          <Button
            className="w-full sm:w-auto"
            onClick={() => {
              setSource("all");
              setPage(1);
            }}
            size="sm"
            variant={source === "all" ? "default" : "outline"}
          >
            All
          </Button>
          <Button
            className="w-full sm:w-auto"
            onClick={() => {
              setSource("hevy");
              setPage(1);
            }}
            size="sm"
            variant={source === "hevy" ? "default" : "outline"}
          >
            Hevy
          </Button>
          <Button
            className="w-full sm:w-auto"
            onClick={() => {
              setSource("strava");
              setPage(1);
            }}
            size="sm"
            variant={source === "strava" ? "default" : "outline"}
          >
            Strava
          </Button>
        </div>
        <div className="grid w-full grid-cols-2 gap-2 sm:flex sm:w-auto sm:gap-3">
          <DateFilterField
            label="From"
            onChange={(nextDate) => {
              setFromDate(nextDate);
              setPage(1);
            }}
            value={fromDate}
          />
          <DateFilterField
            label="To"
            onChange={(nextDate) => {
              setToDate(nextDate);
              setPage(1);
            }}
            value={toDate}
          />
        </div>
      </div>

      {/* Phone: stacked rows */}
      <ul
        className="table-surface min-w-0 divide-y md:hidden"
        data-testid="activities-list"
      >
        {items.length === 0 ? (
          <li className="p-4 text-center text-muted-foreground text-sm">
            No activities found
          </li>
        ) : (
          items.map((workout) => (
            <ActivityListItem
              distanceUnit={distanceUnit}
              elevationUnit={elevationUnit}
              key={workout.id}
              onQuickView={setQuickViewWorkoutId}
              workout={workout}
            />
          ))
        )}
      </ul>

      {/* Table */}
      <div className="hidden min-w-0 md:block" data-testid="activities-table">
        <Table>
          <TableHeader>
            <TableRow>
              <TableHead>Date</TableHead>
              <TableHead>Title/Notes</TableHead>
              <TableHead>Duration</TableHead>
              <TableHead>Type</TableHead>
              {showDistance && <TableHead>Distance</TableHead>}
              {showElevation && <TableHead>Elevation</TableHead>}
              <TableHead>Source</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody>
            {data?.items.length === 0 ? (
              <TableRow>
                <TableCell
                  className="text-center text-muted-foreground"
                  colSpan={columnCount}
                >
                  No activities found
                </TableCell>
              </TableRow>
            ) : (
              items.map((workout) => (
                <TableRow key={workout.id}>
                  <TableCell>
                    {formatAppDate(workout.startTime) ?? "-"}
                  </TableCell>
                  <TableCell className="min-w-44 whitespace-normal">
                    <div className="flex min-w-0 items-start gap-2">
                      <Link
                        className="min-w-0 flex-1 hover:underline"
                        params={{ id: workout.id }}
                        to="/dashboard/fitness/workouts/$id"
                      >
                        <div className="font-medium">
                          {workout.title || "Untitled"}
                        </div>
                        {workout.notes && (
                          <div className="text-muted-foreground text-sm">
                            {workout.notes}
                          </div>
                        )}
                      </Link>
                      {workout.whoop ? (
                        <WhoopDayBadge
                          recoveryScore={workout.whoop.recoveryScore}
                          strain={workout.whoop.strain}
                        />
                      ) : null}
                      <Button
                        aria-label="Quick view workout"
                        className="h-8 w-8 shrink-0"
                        onClick={(e) => {
                          e.preventDefault();
                          setQuickViewWorkoutId(workout.id);
                        }}
                        size="icon"
                        variant="ghost"
                      >
                        <Eye className="h-4 w-4" />
                      </Button>
                    </div>
                  </TableCell>
                  <TableCell>{formatDuration(workout.durationSec)}</TableCell>
                  <TableCell>
                    <Badge variant="outline">{workout.sport}</Badge>
                  </TableCell>
                  {showDistance && (
                    <TableCell>
                      {workout.distanceM != null
                        ? formatDistance(workout.distanceM, distanceUnit, 2)
                        : "-"}
                    </TableCell>
                  )}
                  {showElevation && (
                    <TableCell>
                      {workout.elevationGainM != null
                        ? formatElevation(workout.elevationGainM, elevationUnit)
                        : "-"}
                    </TableCell>
                  )}
                  <TableCell>
                    <SourceBadge providerSlug={workout.providerSlug} />
                  </TableCell>
                </TableRow>
              ))
            )}
          </TableBody>
        </Table>
      </div>

      {/* Pagination */}
      {data?.pagination && data.pagination.totalPages > 1 && (
        <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
          <div className="text-muted-foreground text-sm">
            Page {data.pagination.page} of {data.pagination.totalPages}
          </div>
          <div className="flex gap-2">
            <Button
              disabled={data.pagination.page === 1}
              onClick={() => setPage((p) => p - 1)}
              size="sm"
              variant="outline"
            >
              Previous
            </Button>
            <Button
              disabled={!data.pagination.hasMore}
              onClick={() => setPage((p) => p + 1)}
              size="sm"
              variant="outline"
            >
              Next
            </Button>
          </div>
        </div>
      )}

      {/* Quick view dialog */}
      {quickViewWorkoutId && (
        <WorkoutDialog
          activityId={quickViewWorkoutId}
          onOpenChange={(open) => {
            if (!open) {
              setQuickViewWorkoutId(null);
            }
          }}
          open={!!quickViewWorkoutId}
        />
      )}
    </div>
  );
}

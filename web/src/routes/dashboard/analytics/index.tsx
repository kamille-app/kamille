import { createFileRoute } from "@tanstack/react-router";
import { useQuery } from "@tanstack/react-query";
import { useState, useMemo } from "react";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { ClientOnly } from "@/lib/analytics/client-only";
import { formatAppDateShort } from "@/lib/datetime";
import { LoadFailure } from "@/components/LoadFailure";
import { KpiCard } from "@/components/analytics/KpiCard";
import {
  AnalyticsEmptyState,
  type AnalyticsRange,
} from "@/components/analytics/AnalyticsEmptyState";
import { DistanceOverTime } from "@/components/analytics/charts/DistanceOverTime";
import { ElevationOverTime } from "@/components/analytics/charts/ElevationOverTime";
import { MovingTimeOverTime } from "@/components/analytics/charts/MovingTimeOverTime";
import { VolumeOverTime } from "@/components/analytics/charts/VolumeOverTime";
import { DurationOverTime } from "@/components/analytics/charts/DurationOverTime";
import { TopExercisesBar } from "@/components/analytics/charts/TopExercisesBar";
import { SetsPerWorkoutDist } from "@/components/analytics/charts/SetsPerWorkoutDist";
import { WorkoutsOverTime } from "@/components/analytics/charts/WorkoutsOverTime";
import { AreaCharts, AreaKpis } from "@/components/analytics/AreaAnalytics";
import { formatVolumeForDisplay } from "@/lib/analytics/units";
import { formatDistance } from "@/lib/fitness/distance";
import { formatElevation } from "@/lib/fitness/elevation";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import { Button } from "@/components/ui/button";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import { Card, CardContent } from "@/components/ui/card";
import {
  transformTimeseries,
  transformTopExercises,
} from "@/lib/analytics/transform";
import type { AnalyticsView } from "@/lib/analytics/view";
import {
  ANALYTICS_AREAS,
  AREA_LABEL,
  isAnalyticsArea,
  type AnalyticsArea,
  type AreaAnalytics,
} from "@/lib/analytics/areas";

type DateRange = AnalyticsRange;
type Granularity = "day" | "week" | "month";
/** Workouts (strength or cardio) or one of the other areas Kamille tracks. */
type AnalyticsSection = AnalyticsView | AnalyticsArea;

/** A set height: the shared one is a share of the list, which has two rows. */
const SECTION_TAB_CLASS = "h-9 lg:h-[29px]";

type TimeseriesRow = {
  ts: string;
  workouts: number;
  volume_kg?: number;
  distance_m?: number;
  elevation_gain_m?: number;
  duration_min: number;
  moving_time_min?: number;
};

async function fetchTimeseries(input: {
  fromISO: string;
  toISO: string;
  granularity: Granularity;
  view: AnalyticsView;
  exercise: string;
  timeZone: string;
  fill: "range" | "data";
}): Promise<TimeseriesRow[]> {
  const params = new URLSearchParams({
    from: input.fromISO,
    to: input.toISO,
    granularity: input.granularity,
    view: input.view,
    tz: input.timeZone,
    fill: input.fill,
  });
  if (input.exercise) {
    params.set("exercise", input.exercise);
  }
  const res = await fetch(`/api/analytics/fitness/timeseries?${params}`);
  if (!res.ok) {
    throw new Error("Failed to fetch timeseries");
  }
  const rows = (await res.json()) as TimeseriesRow[];
  return rows.map((row) => ({
    ...row,
    workouts: Number(row.workouts) || 0,
  }));
}

async function fetchArea(input: {
  area: AnalyticsArea;
  fromISO: string;
  toISO: string;
  granularity: Granularity;
  timeZone: string;
  fill: "range" | "data";
}): Promise<AreaAnalytics> {
  const params = new URLSearchParams({
    area: input.area,
    from: input.fromISO,
    to: input.toISO,
    granularity: input.granularity,
    tz: input.timeZone,
    fill: input.fill,
  });
  const res = await fetch(`/api/analytics/areas?${params}`);
  if (!res.ok) {
    throw new Error("Failed to fetch analytics");
  }
  return (await res.json()) as AreaAnalytics;
}

// Helper to get date range from preset
function getDateRange(range: DateRange): { from: Date; to: Date } {
  const to = new Date();
  to.setHours(23, 59, 59, 999);

  if (range === "all") {
    return { from: new Date(2000, 0, 1), to };
  }

  // On the hour, so that coming back finds what is already loaded.
  const from = new Date();
  from.setMinutes(0, 0, 0);
  if (range === "30d") {
    from.setDate(from.getDate() - 30);
  } else if (range === "12w") {
    from.setDate(from.getDate() - 84);
  } else {
    from.setMonth(0, 1);
    from.setHours(0, 0, 0, 0);
  }

  return { from, to };
}

// Auto-suggest granularity based on date range
function getSuggestedGranularity(range: DateRange): Granularity {
  if (range === "30d") {
    return "day";
  }
  if (range === "12w") {
    return "week";
  }
  return "month";
}

export const Route = createFileRoute("/dashboard/analytics/")({
  component: AnalyticsPage,
});

function AnalyticsPage() {
  const [dateRange, setDateRange] = useState<DateRange>("30d");
  const [granularity, setGranularity] = useState<Granularity>("day");
  const [section, setSection] = useState<AnalyticsSection>("strength");
  const area = isAnalyticsArea(section) ? section : null;
  // The workout queries below keep their last view while an area is shown.
  const view: AnalyticsView = area ? "strength" : (section as AnalyticsView);
  const workouts = area === null;
  const [exercise, setExercise] = useState<string>("");
  const timeZone = Intl.DateTimeFormat().resolvedOptions().timeZone;

  // Memoize date range to prevent infinite re-renders
  const { from, to } = useMemo(() => getDateRange(dateRange), [dateRange]);

  // Memoize ISO strings for query keys
  const fromISO = useMemo(() => from.toISOString(), [from]);
  const toISO = useMemo(() => to.toISOString(), [to]);
  const seriesFill = dateRange === "all" ? "data" : "range";

  // Both at once, so the new range is not first asked for by the old step.
  const showRange = (range: DateRange) => {
    setDateRange(range);
    setGranularity(getSuggestedGranularity(range));
  };

  const { data: fitnessPreferences } = useFitnessPreferences();
  const distanceUnit = fitnessPreferences?.fitnessDistanceUnit ?? "km";
  const elevationUnit = fitnessPreferences?.fitnessElevationUnit ?? "m";
  const weightUnit = fitnessPreferences?.fitnessWeightUnit;

  // Fetch overview KPIs
  const overviewQuery = useQuery({
    queryKey: ["analytics-overview", fromISO, toISO, view],
    enabled: workouts,
    queryFn: async () => {
      const params = new URLSearchParams({ from: fromISO, to: toISO, view });
      const res = await fetch(`/api/analytics/fitness/overview?${params}`);
      if (!res.ok) {
        throw new Error("Failed to fetch overview");
      }
      return (await res.json()) as {
        total_workouts: number;
        total_sets?: number;
        total_volume_kg?: number;
        total_distance_m?: number;
        total_elevation_gain_m?: number;
        avg_workout_duration_min: number | null;
        avg_moving_time_min?: number | null;
        last_workout_at: string | null;
      };
    },
  });

  // Fetch timeseries
  const timeseriesQuery = useQuery({
    enabled: workouts,
    queryKey: [
      "analytics-timeseries",
      fromISO,
      toISO,
      granularity,
      view,
      exercise,
      timeZone,
      seriesFill,
    ],
    queryFn: () =>
      fetchTimeseries({
        fromISO,
        toISO,
        granularity,
        view,
        exercise,
        timeZone,
        fill: seriesFill,
      }),
  });

  // Workout counts stay weekly even when the other charts use day or month.
  const weeklyQuery = useQuery({
    enabled: workouts,
    // The same key as above, so grouping by week asks once.
    queryKey: [
      "analytics-timeseries",
      fromISO,
      toISO,
      "week",
      view,
      exercise,
      timeZone,
      seriesFill,
    ],
    queryFn: () =>
      fetchTimeseries({
        fromISO,
        toISO,
        granularity: "week",
        view,
        exercise,
        timeZone,
        fill: seriesFill,
      }),
  });

  // Fetch tops
  const topsQuery = useQuery({
    queryKey: ["analytics-tops", fromISO, toISO, view, exercise],
    enabled: workouts,
    queryFn: async () => {
      const params = new URLSearchParams({
        from: fromISO,
        to: toISO,
        view,
        limit: "10",
      });
      if (exercise) {
        params.set("exercise", exercise);
      }
      const res = await fetch(`/api/analytics/fitness/tops?${params}`);
      if (!res.ok) {
        throw new Error("Failed to fetch tops");
      }
      return (await res.json()) as {
        top_exercises_by_volume: Array<{ exercise: string; volume_kg: number }>;
        top_exercises_by_sets: Array<{ exercise: string; sets: number }>;
        sets_per_workout: Array<{ bucket: string; count: number }>;
      };
    },
  });

  const areaRowsQuery = useQuery({
    queryKey: [
      "analytics-area",
      area,
      fromISO,
      toISO,
      granularity,
      timeZone,
      seriesFill,
    ],
    enabled: area !== null,
    queryFn: () =>
      fetchArea({
        area: area as AnalyticsArea,
        fromISO,
        toISO,
        granularity,
        timeZone,
        fill: seriesFill,
      }),
  });

  const overview = overviewQuery.data;
  const timeseries = timeseriesQuery.data;
  const weeklyWorkouts = weeklyQuery.data;
  const tops = topsQuery.data;
  const areaData = areaRowsQuery.data;
  /** A chart whose numbers did not load is left out, and must be named. */
  const chartQueries = [timeseriesQuery, weeklyQuery, topsQuery];
  const failedCharts = chartQueries.filter(
    (query) => query.isError && !query.data
  );

  // Transform data for charts
  const timeseriesData =
    timeseries && weightUnit ? transformTimeseries(timeseries, weightUnit) : [];
  const timeseriesDataStrava = timeseries || [];
  const topExercisesData =
    tops && weightUnit
      ? transformTopExercises(tops.top_exercises_by_volume, weightUnit)
      : [];

  const isLoading =
    workouts &&
    [overviewQuery, ...chartQueries].some((query) => query.isPending);

  // No workouts at all for this view and range: show one empty state instead
  // of a row of zeros. With an exercise filter the KPIs still count every
  // workout, so only the charts give way when the filter matches nothing.
  const hasWorkouts = (overview?.total_workouts ?? 0) > 0;
  const exerciseMatches =
    !(exercise && timeseries) || timeseries.some((row) => row.workouts > 0);
  const hasSetsDistribution = (tops?.sets_per_workout ?? []).some(
    (bucket) => bucket.count > 0
  );
  const emptyState = (
    <AnalyticsEmptyState
      exercise={hasWorkouts ? exercise : undefined}
      onClearExercise={() => setExercise("")}
      onShowAllTime={() => showRange("all")}
      onSwitchView={setSection}
      range={dateRange}
      view={section}
    />
  );

  return (
    <div className="flex min-w-0 flex-1 flex-col gap-6">
      <DocumentTitle parts={["Analytics"]} />
      <PageHeader
        subtitle="Track and analyze your fitness data over time"
        title="Analytics"
      />

      {/* Strength: Hevy + manual lifting. Cardio: Strava + manual cardio.
          The rest are the other things Kamille tracks. The list wraps onto a
          second row on narrow screens instead of scrolling sideways. */}
      <Tabs
        className="gap-6"
        onValueChange={(val) => setSection(val as AnalyticsSection)}
        value={section}
      >
        <TabsList
          aria-label="Show"
          className="h-auto w-full flex-wrap rounded-3xl"
        >
          <TabsTrigger className={SECTION_TAB_CLASS} value="strength">
            Strength
          </TabsTrigger>
          <TabsTrigger className={SECTION_TAB_CLASS} value="cardio">
            Cardio
          </TabsTrigger>
          {/* Workouts on the left, everything else on the right. */}
          <span
            aria-hidden
            className="mx-1 hidden h-5 w-px bg-border lg:block"
          />
          {ANALYTICS_AREAS.map((item) => (
            <TabsTrigger className={SECTION_TAB_CLASS} key={item} value={item}>
              {AREA_LABEL[item]}
            </TabsTrigger>
          ))}
        </TabsList>

        <TabsContent className="flex min-w-0 flex-col gap-6" value={section}>
          {/* Filters */}
          <Card>
            <CardContent>
              <div className="grid gap-3 sm:grid-cols-2 xl:flex xl:flex-wrap">
                {/* Date range presets */}
                <div className="grid grid-cols-2 gap-2 sm:col-span-2 sm:grid-cols-4 xl:flex">
                  <Button
                    className="w-full whitespace-nowrap xl:w-auto"
                    onClick={() => showRange("30d")}
                    size="sm"
                    variant={dateRange === "30d" ? "default" : "outline"}
                  >
                    Last 30 days
                  </Button>
                  <Button
                    className="w-full whitespace-nowrap xl:w-auto"
                    onClick={() => showRange("12w")}
                    size="sm"
                    variant={dateRange === "12w" ? "default" : "outline"}
                  >
                    Last 12 weeks
                  </Button>
                  <Button
                    className="w-full whitespace-nowrap xl:w-auto"
                    onClick={() => showRange("ytd")}
                    size="sm"
                    variant={dateRange === "ytd" ? "default" : "outline"}
                  >
                    YTD
                  </Button>
                  <Button
                    className="w-full whitespace-nowrap xl:w-auto"
                    onClick={() => showRange("all")}
                    size="sm"
                    variant={dateRange === "all" ? "default" : "outline"}
                  >
                    All time
                  </Button>
                </div>

                {/* Granularity */}
                <Tabs
                  onValueChange={(val) => setGranularity(val as Granularity)}
                  value={granularity}
                >
                  <TabsList aria-label="Group by" className="w-full xl:w-auto">
                    <TabsTrigger aria-controls={undefined} value="day">
                      Day
                    </TabsTrigger>
                    <TabsTrigger aria-controls={undefined} value="week">
                      Week
                    </TabsTrigger>
                    <TabsTrigger aria-controls={undefined} value="month">
                      Month
                    </TabsTrigger>
                  </TabsList>
                </Tabs>

                {/* Exercise filter */}
                {workouts && (
                  <Input
                    aria-label="Filter by exercise"
                    className="w-full sm:col-span-2 xl:max-w-xs"
                    onChange={(e) => setExercise(e.target.value)}
                    placeholder="Filter by exercise..."
                    value={exercise}
                  />
                )}
              </div>
            </CardContent>
          </Card>

          {area ? (
            areaRowsQuery.isError && !areaData ? (
              <LoadFailure onRetry={areaRowsQuery.refetch}>
                Couldn't load these numbers.
              </LoadFailure>
            ) : !areaData ? (
              <>
                <div className="grid grid-cols-2 gap-4 xl:grid-cols-5">
                  {[...new Array(5)].map((_, i) => (
                    <Skeleton
                      className="h-24"
                      key={`area-kpi-skeleton-${i + 1}`}
                    />
                  ))}
                </div>
                <Skeleton className="h-[300px]" />
              </>
            ) : areaData.hasData ? (
              <>
                <AreaKpis data={areaData} />
                <AreaCharts data={areaData} />
              </>
            ) : (
              emptyState
            )
          ) : (
            <>
              {/* KPI Cards */}
              {isLoading ? (
                <div className="grid grid-cols-2 gap-4 xl:grid-cols-5">
                  {[...new Array(5)].map((_, i) => (
                    <Skeleton className="h-24" key={`kpis-skeleton-${i + 1}`} />
                  ))}
                </div>
              ) : !overview ? (
                <LoadFailure onRetry={overviewQuery.refetch}>
                  Couldn't load your workout totals.
                </LoadFailure>
              ) : !hasWorkouts ? (
                emptyState
              ) : (
                <div className="grid grid-cols-2 gap-4 xl:grid-cols-5">
                  <KpiCard
                    title="Total Workouts"
                    value={overview?.total_workouts || 0}
                  />
                  {view === "strength" ? (
                    <>
                      <KpiCard
                        title="Total Sets"
                        value={overview?.total_sets || 0}
                      />
                      <KpiCard
                        title="Total Volume"
                        value={
                          overview &&
                          weightUnit &&
                          overview.total_volume_kg !== undefined
                            ? formatVolumeForDisplay(
                                overview.total_volume_kg,
                                weightUnit,
                                0
                              )
                            : "-"
                        }
                      />
                    </>
                  ) : (
                    <>
                      <KpiCard
                        title="Total Distance"
                        value={
                          overview?.total_distance_m
                            ? formatDistance(
                                overview.total_distance_m,
                                distanceUnit
                              )
                            : "-"
                        }
                      />
                      <KpiCard
                        title="Total Elevation"
                        value={
                          overview?.total_elevation_gain_m
                            ? formatElevation(
                                overview.total_elevation_gain_m,
                                elevationUnit
                              )
                            : "-"
                        }
                      />
                    </>
                  )}
                  <KpiCard
                    title={
                      view === "cardio" ? "Avg Moving Time" : "Avg Duration"
                    }
                    value={
                      view === "cardio"
                        ? overview?.avg_moving_time_min
                          ? `${Math.round(overview.avg_moving_time_min)} min`
                          : "-"
                        : overview?.avg_workout_duration_min
                          ? `${Math.round(overview.avg_workout_duration_min)} min`
                          : "-"
                    }
                  />
                  <KpiCard
                    className="col-span-2 xl:col-span-1"
                    title="Last Workout"
                    value={
                      overview?.last_workout_at
                        ? (formatAppDateShort(overview.last_workout_at) ?? "-")
                        : "-"
                    }
                  />
                </div>
              )}

              {!isLoading && failedCharts.length > 0 ? (
                <LoadFailure
                  onRetry={() =>
                    Promise.all(failedCharts.map((query) => query.refetch()))
                  }
                >
                  {failedCharts.length === chartQueries.length
                    ? "Couldn't load the charts."
                    : "Couldn't load some of the charts."}
                </LoadFailure>
              ) : null}

              {/* Charts Grid */}
              <ClientOnly>
                {isLoading ? (
                  <div className="grid grid-cols-1 gap-4">
                    {[...new Array(5)].map((_, i) => (
                      <Skeleton
                        className="h-[300px]"
                        key={`charts-skeleton-${i + 1}`}
                      />
                    ))}
                  </div>
                ) : overview && !hasWorkouts ? null : !exerciseMatches ? (
                  emptyState
                ) : (
                  <div className="grid grid-cols-1 gap-4">
                    {view === "strength" ? (
                      <>
                        {(weeklyWorkouts?.length ?? 0) > 0 && (
                          <WorkoutsOverTime
                            data={weeklyWorkouts ?? []}
                            from={from}
                            startAtFirstPoint={dateRange === "all"}
                            timeZone={timeZone}
                            to={to}
                          />
                        )}
                        {timeseriesData.length > 0 && (
                          <>
                            {weightUnit && (
                              <VolumeOverTime
                                data={timeseriesData}
                                unit={weightUnit}
                              />
                            )}
                            <DurationOverTime data={timeseriesData} />
                          </>
                        )}
                        {topExercisesData.length > 0 && weightUnit && (
                          <TopExercisesBar
                            data={topExercisesData}
                            unit={weightUnit}
                          />
                        )}
                        {tops && hasSetsDistribution && (
                          <SetsPerWorkoutDist data={tops.sets_per_workout} />
                        )}
                      </>
                    ) : (
                      <>
                        {(weeklyWorkouts?.length ?? 0) > 0 && (
                          <WorkoutsOverTime
                            data={weeklyWorkouts ?? []}
                            from={from}
                            startAtFirstPoint={dateRange === "all"}
                            timeZone={timeZone}
                            to={to}
                          />
                        )}
                        {timeseriesDataStrava.length > 0 && (
                          <>
                            <DistanceOverTime
                              data={timeseriesDataStrava.map((d) => ({
                                ts: d.ts,
                                distance_m: d.distance_m || 0,
                              }))}
                              unit={distanceUnit}
                            />
                            <ElevationOverTime
                              data={timeseriesDataStrava.map((d) => ({
                                ts: d.ts,
                                elevation_gain_m: d.elevation_gain_m || 0,
                              }))}
                              unit={elevationUnit}
                            />
                            <MovingTimeOverTime
                              data={timeseriesDataStrava.map((d) => ({
                                ts: d.ts,
                                moving_time_min: d.moving_time_min || 0,
                              }))}
                            />
                          </>
                        )}
                      </>
                    )}
                  </div>
                )}
              </ClientOnly>
            </>
          )}
        </TabsContent>
      </Tabs>
    </div>
  );
}

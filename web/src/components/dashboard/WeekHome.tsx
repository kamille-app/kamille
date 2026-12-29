import { useQuery } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useEffect } from "react";
import { useCalendar } from "@/components/calendar/use-calendar";
import { StreakAndGoals } from "@/components/dashboard/StreakAndGoals";
import { WeekPanel } from "@/components/dashboard/WeekPanel";
import { LoadFailure } from "@/components/LoadFailure";
import { useWeeklyGoals } from "@/components/goals/api";
import { FluidCard } from "@/components/nutrition/FluidCard";
import { nutritionFetch, type FluidDay } from "@/components/nutrition/types";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { Button } from "@/components/ui/button";
import { Skeleton } from "@/components/ui/skeleton";
import { useLocalToday } from "@/hooks/use-local-today";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import {
  addCalendarDays,
  mondayOnOrBefore,
  readBrowserTimeZone,
  type TrainingWeek,
} from "@/lib/training-week/assemble";
import { fetchWeatherRange, weatherFreshness } from "@/lib/weather/client";

type WeekHomeProps = {
  week?: string;
};

async function fetchTrainingWeek(
  week: string | undefined,
  timeZone: string
): Promise<TrainingWeek> {
  const params = new URLSearchParams();
  params.set("timeZone", timeZone);
  if (week != null) {
    params.set("week", week);
  }
  const response = await fetch(`/api/training-week?${params.toString()}`, {
    credentials: "same-origin",
  });
  if (!response.ok) {
    let detail = "";
    try {
      const body = (await response.json()) as {
        details?: unknown;
        error?: unknown;
      };
      if (typeof body.details === "string" && body.details.length > 0) {
        detail = body.details;
      } else if (typeof body.error === "string" && body.error.length > 0) {
        detail = body.error;
      }
    } catch {
      detail = "";
    }
    throw new Error(
      detail
        ? `Failed to load training week (${response.status}): ${detail}`
        : `Failed to load training week (${response.status})`
    );
  }
  return (await response.json()) as TrainingWeek;
}

export function WeekHome({ week }: WeekHomeProps) {
  const navigate = useNavigate();
  const timeZone = readBrowserTimeZone();
  const { data: preferences } = useFitnessPreferences();
  const distanceUnit = preferences?.fitnessDistanceUnit === "mi" ? "mi" : "km";
  const weightUnit = preferences?.fitnessWeightUnit === "lbs" ? "lbs" : "kg";

  const weekQuery = useQuery({
    queryKey: ["training-week", week ?? "current", timeZone],
    queryFn: () => fetchTrainingWeek(week, timeZone),
  });
  // Always the week that contains today, so the Today row stays put when
  // the week switcher moves the panel below it. On the current week this
  // is the same request as weekQuery.
  const currentWeekQuery = useQuery({
    queryKey: ["training-week", "current", timeZone],
    queryFn: () => fetchTrainingWeek(undefined, timeZone),
  });

  const data = weekQuery.data;
  const weekStart = data?.weekStart;
  const currentWeek = currentWeekQuery.data;
  const currentStart = currentWeek?.weekStart;

  // Their card only shows with the week, but need not wait for it.
  const goals = useWeeklyGoals();

  // Loaded on its own so a slow weather service never holds up the week.
  const weatherQuery = useQuery({
    queryKey: ["weather", weekStart],
    queryFn: () =>
      fetchWeatherRange(weekStart ?? "", addCalendarDays(weekStart ?? "", 6)),
    enabled: weekStart != null,
    ...weatherFreshness,
    retry: 1,
  });
  const todayWeatherQuery = useQuery({
    queryKey: ["weather", currentStart],
    queryFn: () =>
      fetchWeatherRange(
        currentStart ?? "",
        addCalendarDays(currentStart ?? "", 6)
      ),
    enabled: currentStart != null,
    ...weatherFreshness,
    retry: 1,
  });

  // Today's fluid, for the water buttons in the Today card. Only once
  // nutrition is set up, so the Dashboard doesn't ask for it otherwise.
  const fluidDate = currentWeek?.today;
  const fluidQuery = useQuery({
    queryKey: ["nutrition-fluid", fluidDate],
    queryFn: () =>
      nutritionFetch<{ fluid: FluidDay }>(
        `/api/nutrition/water?date=${fluidDate ?? ""}`
      ),
    enabled:
      fluidDate != null && currentWeek?.summary.nutrition.configured === true,
  });

  // Also on its own: the week never waits for the calendar, and shows
  // without events when it fails.
  const calendar = useCalendar(useLocalToday());

  useEffect(() => {
    if (!data) {
      return;
    }
    if (data.isCurrentWeek) {
      if (week) {
        navigate({ to: "/dashboard", search: {}, replace: true });
      }
      return;
    }
    // Past weeks stay Monday-to-Sunday. Never write a slid default start
    // (which may be Friday–Wednesday) into the address.
    if (
      week !== data.weekStart &&
      mondayOnOrBefore(data.weekStart) === data.weekStart
    ) {
      navigate({
        to: "/dashboard",
        search: { week: data.weekStart },
        replace: true,
      });
    }
  }, [data, navigate, week]);

  if (weekQuery.isLoading) {
    return (
      <>
        <DocumentTitle parts={["Dashboard"]} />
        <Skeleton className="h-72 w-full" />
      </>
    );
  }

  if (weekQuery.isError || !data) {
    return (
      <div className="flex flex-col gap-6">
        <DocumentTitle parts={["Dashboard"]} />
        <PageHeader
          subtitle="Couldn't load this training week."
          title="This week"
        />
        <Button onClick={() => weekQuery.refetch()} variant="outline">
          Try again
        </Button>
      </div>
    );
  }

  return (
    <WeekPanel
      calendar={calendar}
      distanceUnit={distanceUnit}
      streakAndGoals={<StreakAndGoals goals={goals} />}
      onNext={() => {
        if (data.nextWeek) {
          navigate({
            to: "/dashboard",
            search: { week: data.nextWeek ?? undefined },
          });
        }
      }}
      onPrevious={() =>
        navigate({
          to: "/dashboard",
          search: { week: data.previousWeek },
        })
      }
      onThisWeek={() => navigate({ to: "/dashboard", search: {} })}
      today={
        currentWeek
          ? {
              week: currentWeek,
              weather: todayWeatherQuery.data,
              fluid:
                fluidQuery.data?.fluid && fluidDate ? (
                  <FluidCard
                    className="border-border border-t pt-3"
                    compact
                    date={fluidDate}
                    fluid={fluidQuery.data.fluid}
                  />
                ) : undefined,
            }
          : undefined
      }
      todayFallback={
        currentWeekQuery.isError && !currentWeekQuery.isFetching ? (
          <LoadFailure
            className="surface-content content-center justify-center rounded-[1.25rem] px-4 py-3"
            onRetry={currentWeekQuery.refetch}
          >
            Couldn't load today.
          </LoadFailure>
        ) : (
          <Skeleton className="min-h-72 rounded-[1.25rem]" />
        )
      }
      weather={weatherQuery.data}
      week={data}
      weightUnit={weightUnit}
    />
  );
}

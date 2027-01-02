import {
  QueryClient,
  QueryClientProvider,
  type UseQueryResult,
} from "@tanstack/react-query";
import { type ReactNode, useState } from "react";
import { DashboardHome } from "@/components/dashboard/DashboardHome";
import { WeekPanel } from "@/components/dashboard/WeekPanel";
import {
  sampleGoals,
  sampleStreak,
  sampleTrainingWeek,
} from "@/components/explore/sample-days";
import { WeeklyGoalsBar } from "@/components/goals/WeeklyGoalsBar";
import { StreakBar } from "@/components/streak/StreakBar";
import { localToday } from "@/lib/tasks/view";
import type { WeeklyGoals } from "@/lib/weekly-goals/weeks";

const GOALS = {
  data: sampleGoals(),
  isError: false,
  isFetching: false,
} as UseQueryResult<WeeklyGoals>;

const stay = () => {};

/**
 * The real Dashboard with the sample week. The streak is put where its
 * request would have, so nothing is asked of a server.
 */
export function SampleDashboard({
  beside,
  keepGoals = true,
  inToday,
  below,
}: {
  /** One more part of the card with the streak. */
  beside?: ReactNode;
  keepGoals?: boolean;
  /** At the bottom of the Today card. */
  inToday?: ReactNode;
  below?: ReactNode;
}) {
  const [client] = useState(() => {
    const seeded = new QueryClient({
      defaultOptions: { queries: { staleTime: Number.POSITIVE_INFINITY } },
    });
    seeded.setQueryData(["streak", localToday()], sampleStreak());
    return seeded;
  });
  const week = sampleTrainingWeek();
  return (
    <QueryClientProvider client={client}>
      <DashboardHome
        media={below}
        showIntegrations={false}
        showProfile={false}
        week={
          <WeekPanel
            distanceUnit="km"
            onNext={stay}
            onPrevious={stay}
            onThisWeek={stay}
            streakAndGoals={
              <section
                aria-label="Streak and habits"
                className="surface-content flex min-w-0 flex-col divide-y divide-border rounded-[1.25rem]"
              >
                <StreakBar />
                {keepGoals ? <WeeklyGoalsBar goals={GOALS} /> : null}
                {beside}
              </section>
            }
            today={{ week, fluid: inToday }}
            week={week}
            weightUnit="kg"
          />
        }
      />
    </QueryClientProvider>
  );
}

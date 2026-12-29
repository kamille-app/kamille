import type { UseQueryResult } from "@tanstack/react-query";
import { WeeklyGoalsBar } from "@/components/goals/WeeklyGoalsBar";
import { StreakBar } from "@/components/streak/StreakBar";
import type { WeeklyGoals } from "@/lib/weekly-goals/weeks";

/**
 * The daily streak and this week's goals in one card: beside Today on a wide
 * screen, and above it on a narrow one. See `progress-row.ts`.
 */
export function StreakAndGoals({
  goals,
}: {
  goals: UseQueryResult<WeeklyGoals>;
}) {
  return (
    <section
      aria-label="Streak and weekly goals"
      className="surface-content flex min-w-0 flex-col divide-y divide-border rounded-[1.25rem]"
      data-testid="streak-and-goals"
    >
      <StreakBar />
      <WeeklyGoalsBar goals={goals} />
    </section>
  );
}

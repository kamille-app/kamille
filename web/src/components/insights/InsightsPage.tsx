import { MonthComparison } from "@/components/insights/MonthComparison";
import { PairExplorer } from "@/components/insights/PairExplorer";
import { YearCalendar } from "@/components/insights/YearCalendar";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { type InsightsData, trackedMeasures } from "@/lib/insights/series";

/**
 * Areas of one person's life next to each other: this month and last, two
 * measures on one time axis, and the year in days. The page counts and
 * averages. It never says why, and it says when chance is explanation enough.
 */
export function InsightsPage({ data }: { data: InsightsData }) {
  const measures = trackedMeasures(data);
  return (
    <div className="flex min-w-0 flex-1 flex-col gap-10">
      <DocumentTitle parts={["Insights"]} />
      <PageHeader
        subtitle="What changed, and what changed with it"
        title="Insights"
      />
      {measures.length === 0 ? (
        <p className="text-muted-foreground">
          Nothing to show yet. Log a meal, a workout or a task, or connect a
          service, and come back in a week or two.
        </p>
      ) : (
        <>
          <MonthComparison data={data} measures={measures} />
          {measures.length > 1 ? (
            <PairExplorer data={data} measures={measures} />
          ) : null}
          <YearCalendar data={data} measures={measures} />
        </>
      )}
    </div>
  );
}

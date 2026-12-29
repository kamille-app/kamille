import { useProvider } from "@/lib/integrations/availability";
import { Link } from "@tanstack/react-router";
import { BarChart3 } from "lucide-react";
import type { ReactNode } from "react";
import { Button } from "@/components/ui/button";
import { Card, CardContent } from "@/components/ui/card";
import {
  AREA_DEFINITIONS,
  isAnalyticsArea,
  type AnalyticsArea,
} from "@/lib/analytics/areas";
import type { AnalyticsView } from "@/lib/analytics/view";

export type AnalyticsRange = "30d" | "12w" | "ytd" | "all";

const RANGE_LABEL: Record<AnalyticsRange, string> = {
  "30d": "in the last 30 days",
  "12w": "in the last 12 weeks",
  ytd: "this year",
  all: "yet",
};

const VIEW_LABEL: Record<AnalyticsView, string> = {
  strength: "strength",
  cardio: "cardio",
};

type AnalyticsEmptyStateProps = {
  view: AnalyticsView | AnalyticsArea;
  range: AnalyticsRange;
  exercise?: string;
  onShowAllTime: () => void;
  onSwitchView: (view: AnalyticsView) => void;
  onClearExercise: () => void;
};

/** Shown in place of the KPIs and charts when the filters match nothing. */
export function AnalyticsEmptyState({
  view,
  range,
  exercise,
  onShowAllTime,
  onSwitchView,
  onClearExercise,
}: AnalyticsEmptyStateProps) {
  const whoop = useProvider("whoop");
  const canConnect = useProvider(view === "strength" ? "hevy" : "strava");
  if (view === "recovery" && !whoop) {
    return (
      <EmptyCard
        title="No recovery data"
        hint="Recovery tracking is unavailable on this server."
      />
    );
  }
  if (isAnalyticsArea(view)) {
    const area = AREA_DEFINITIONS[view];
    return (
      <EmptyCard
        hint={area.emptyHint}
        title={`${area.emptyTitle} ${RANGE_LABEL[range]}`}
      >
        {range !== "all" && (
          <Button onClick={onShowAllTime} size="sm">
            Show all time
          </Button>
        )}
        <Button asChild size="sm" variant="outline">
          <Link to={area.emptyAction.to}>{area.emptyAction.label}</Link>
        </Button>
      </EmptyCard>
    );
  }

  const otherView: AnalyticsView = view === "strength" ? "cardio" : "strength";
  const title = exercise
    ? `No ${exercise} sets ${RANGE_LABEL[range]}`
    : `No ${VIEW_LABEL[view]} workouts ${RANGE_LABEL[range]}`;
  const hint = exercise
    ? "Check the exercise name, or clear the filter to see every workout."
    : !canConnect
      ? "Workouts you log in Kamille show up here."
      : view === "strength"
        ? "Workouts from Hevy and strength sessions you log in Kamille show up here."
        : "Activities from Strava and runs, rides, walks and hikes you log in Kamille show up here.";

  return (
    <EmptyCard hint={hint} title={title}>
      {exercise ? (
        <Button onClick={onClearExercise} size="sm">
          Clear filter
        </Button>
      ) : (
        <>
          {range !== "all" && (
            <Button onClick={onShowAllTime} size="sm">
              Show all time
            </Button>
          )}
          <Button
            onClick={() => onSwitchView(otherView)}
            size="sm"
            variant="outline"
          >
            Show {VIEW_LABEL[otherView]}
          </Button>
          {canConnect && (
            <Button asChild size="sm" variant="ghost">
              <Link to="/dashboard/integrations">Connect an app</Link>
            </Button>
          )}
        </>
      )}
    </EmptyCard>
  );
}

function EmptyCard({
  title,
  hint,
  children,
}: {
  title: string;
  hint: string;
  children?: ReactNode;
}) {
  return (
    <Card data-testid="analytics-empty-state">
      <CardContent className="flex flex-col items-center gap-3 px-6 py-12 text-center">
        <div className="flex size-12 items-center justify-center rounded-full bg-muted text-muted-foreground">
          <BarChart3 aria-hidden className="size-6" />
        </div>
        <h2 className="font-semibold text-lg">{title}</h2>
        <p className="max-w-md text-muted-foreground text-sm">{hint}</p>
        <div className="mt-2 flex flex-wrap justify-center gap-2">
          {children}
        </div>
      </CardContent>
    </Card>
  );
}

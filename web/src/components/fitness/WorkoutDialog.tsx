import { useQuery } from "@tanstack/react-query";
import {
  Dialog,
  DialogContent,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { Badge } from "@/components/ui/badge";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { Skeleton } from "@/components/ui/skeleton";
import { Fragment } from "react";
import { formatAppDateTime } from "@/lib/datetime";
import { formatDistance, type DistanceUnit } from "@/lib/fitness/distance";
import { formatLoggedSetDistance } from "@/lib/fitness/display-units";
import { formatElevation } from "@/lib/fitness/elevation";
import { useFitnessPreferences } from "@/lib/fitness/use-fitness-preferences";
import { formatWeight, formatVolume } from "@/lib/fitness/weight";
import { WhoopDayBadge } from "@/components/health/WhoopDayBadge";
import { readBrowserTimeZone } from "@/lib/training-week/assemble";
import { SaveAsRoutineButton } from "@/components/fitness/SaveAsRoutineButton";
import { WorkoutActions } from "@/components/fitness/WorkoutActions";
import { displayedSetNumber } from "@/lib/fitness/set-kind";

type WorkoutDialogProps = {
  activityId: string;
  open: boolean;
  onOpenChange: (open: boolean) => void;
};

type WorkoutDetailData = {
  activity: {
    id: string;
    source?: string | null;
    title: string | null;
    notes: string | null;
    providerSlug: string | null;
    sport: string;
    startTime: string | null;
    endTime: string | null;
    durationSec: number | null;
    distanceM: number | null;
    elevationGainM: number | null;
    caloriesKcal: number | null;
    avgHr: number | null;
    maxHr: number | null;
    visibility: string;
    createdAt: string;
  };
  sets: Array<{
    exerciseName: string;
    setType?: string | null;
    reps: number | null;
    weightKg: string | number | null;
    durationSec: number | null;
    distanceM?: number | null;
    trackingType?: string | null;
    notes: string | null;
    orderIndex: number;
  }>;
  setsCount: number;
  volumeKg: number;
  whoop?: {
    recoveryScore: number | null;
    strain: number | null;
  } | null;
};

export function WorkoutDialog({
  activityId,
  open,
  onOpenChange,
}: WorkoutDialogProps) {
  const { data: preferences } = useFitnessPreferences();
  const weightUnit = preferences?.fitnessWeightUnit || "kg";
  const distanceUnit = preferences?.fitnessDistanceUnit || "km";
  const elevationUnit = preferences?.fitnessElevationUnit || "m";

  // Fetch workout data
  const { data, isLoading, error } = useQuery<WorkoutDetailData>({
    queryKey: ["workout", activityId],
    queryFn: async () => {
      const timeZone = encodeURIComponent(readBrowserTimeZone());
      const response = await fetch(
        `/api/fitness/workouts/${activityId}?tz=${timeZone}`
      );
      if (!response.ok) {
        throw new Error("Failed to fetch workout");
      }
      return response.json();
    },
    enabled: open && !!activityId,
  });

  const formatDuration = (durationSec: number | null) => {
    if (!durationSec) {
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
  };

  const formatSetDuration = (durationSec: number | null) => {
    if (!durationSec) {
      return "-";
    }
    const minutes = Math.floor(durationSec / 60);
    const seconds = durationSec % 60;
    if (minutes > 0) {
      return `${minutes}m ${seconds}s`;
    }
    return `${seconds}s`;
  };

  // Group sets by exercise name
  const groupedSets =
    data?.sets.reduce(
      (acc, set) => {
        const exerciseName = set.exerciseName || "Unknown Exercise";
        if (!acc[exerciseName]) {
          acc[exerciseName] = [];
        }
        acc[exerciseName].push(set);
        return acc;
      },
      {} as Record<string, typeof data.sets>
    ) || {};
  const showSetDistance = (data?.sets ?? []).some(
    (set) => set.distanceM != null
  );
  const setColumnCount = showSetDistance ? 6 : 5;

  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent className="max-h-[90vh] max-w-4xl overflow-y-auto">
        <DialogHeader>
          <DialogTitle className="flex items-center gap-3">
            {isLoading ? (
              <Skeleton className="h-6 w-48" />
            ) : (
              <>
                {data?.activity.title ||
                  (data?.activity.sport === "strength"
                    ? "Workout"
                    : "Activity")}
                {data?.activity.providerSlug && (
                  <Badge variant="secondary">
                    {data.activity.providerSlug}
                  </Badge>
                )}
              </>
            )}
          </DialogTitle>
        </DialogHeader>

        {isLoading ? (
          <div className="space-y-4">
            <Skeleton className="h-20 w-full" />
            <Skeleton className="h-64 w-full" />
          </div>
        ) : error ? (
          <div className="text-destructive text-sm">
            Failed to load workout details.
          </div>
        ) : data ? (
          <div className="space-y-4">
            {/* Meta info */}
            {data.activity.startTime && (
              <div className="flex flex-wrap items-center gap-2 text-muted-foreground text-sm">
                <span>{formatAppDateTime(data.activity.startTime)}</span>
                {data.whoop ? (
                  <WhoopDayBadge
                    recoveryScore={data.whoop.recoveryScore}
                    strain={data.whoop.strain}
                  />
                ) : null}
              </div>
            )}
            <div className="flex flex-wrap gap-2">
              <WorkoutActions
                activityId={data.activity.id}
                editable={
                  data.activity.source === "manual" &&
                  !data.activity.providerSlug
                }
                onDeleted={() => onOpenChange(false)}
              />
              <SaveAsRoutineButton
                activityId={data.activity.id}
                key={data.activity.id}
                sport={data.activity.sport}
              />
            </div>

            {/* Metric chips */}
            <div className="flex flex-wrap gap-3">
              <div className="rounded-lg border bg-card px-3 py-2">
                <div className="text-muted-foreground text-xs">Duration</div>
                <div className="font-semibold text-sm">
                  {formatDuration(data.activity.durationSec)}
                </div>
              </div>
              {/* Show strength-specific metrics for strength workouts */}
              {data.activity.sport === "strength" ? (
                <>
                  <div className="rounded-lg border bg-card px-3 py-2">
                    <div className="text-muted-foreground text-xs">Volume</div>
                    <div className="font-semibold text-sm">
                      {formatVolume(data.volumeKg, weightUnit)}
                    </div>
                  </div>
                  <div className="rounded-lg border bg-card px-3 py-2">
                    <div className="text-muted-foreground text-xs">Sets</div>
                    <div className="font-semibold text-sm">
                      {data.setsCount}
                    </div>
                  </div>
                </>
              ) : (
                <>
                  {/* Show cardio-specific metrics for other activities */}
                  {data.activity.distanceM !== null && (
                    <div className="rounded-lg border bg-card px-3 py-2">
                      <div className="text-muted-foreground text-xs">
                        Distance
                      </div>
                      <div className="font-semibold text-sm">
                        {formatDistance(
                          data.activity.distanceM,
                          distanceUnit,
                          2
                        )}
                      </div>
                    </div>
                  )}
                  {data.activity.elevationGainM !== null && (
                    <div className="rounded-lg border bg-card px-3 py-2">
                      <div className="text-muted-foreground text-xs">
                        Elevation
                      </div>
                      <div className="font-semibold text-sm">
                        {formatElevation(
                          data.activity.elevationGainM,
                          elevationUnit
                        )}
                      </div>
                    </div>
                  )}
                  {data.activity.avgHr !== null && (
                    <div className="rounded-lg border bg-card px-3 py-2">
                      <div className="text-muted-foreground text-xs">
                        Avg HR
                      </div>
                      <div className="font-semibold text-sm">
                        {data.activity.avgHr} bpm
                      </div>
                    </div>
                  )}
                  {data.activity.maxHr !== null && (
                    <div className="rounded-lg border bg-card px-3 py-2">
                      <div className="text-muted-foreground text-xs">
                        Max HR
                      </div>
                      <div className="font-semibold text-sm">
                        {data.activity.maxHr} bpm
                      </div>
                    </div>
                  )}
                </>
              )}
              {data.activity.caloriesKcal && (
                <div className="rounded-lg border bg-card px-3 py-2">
                  <div className="text-muted-foreground text-xs">Calories</div>
                  <div className="font-semibold text-sm">
                    {data.activity.caloriesKcal} kcal
                  </div>
                </div>
              )}
            </div>

            {/* Notes */}
            {data.activity.notes && (
              <div className="rounded-lg border bg-card p-3">
                <h3 className="mb-1 font-semibold text-xs">Notes</h3>
                <p className="whitespace-pre-wrap text-muted-foreground text-xs">
                  {data.activity.notes}
                </p>
              </div>
            )}

            {/* Sets table - only show for strength workouts */}
            {data.activity.sport === "strength" && (
              <div className="min-w-0">
                <Table>
                  <TableHeader>
                    <TableRow>
                      <TableHead>Set #</TableHead>
                      <TableHead>Reps</TableHead>
                      <TableHead>
                        Weight ({weightUnit === "lbs" ? "lbs" : "kg"})
                      </TableHead>
                      <TableHead>Duration</TableHead>
                      {showSetDistance ? <TableHead>Distance</TableHead> : null}
                      <TableHead>Notes</TableHead>
                    </TableRow>
                  </TableHeader>
                  <TableBody>
                    {data.sets.length === 0 ? (
                      <TableRow>
                        <TableCell
                          className="text-center text-muted-foreground"
                          colSpan={setColumnCount}
                        >
                          No sets recorded
                        </TableCell>
                      </TableRow>
                    ) : (
                      Object.entries(groupedSets).map(
                        ([exerciseName, exerciseSets]) => (
                          <Fragment key={exerciseName}>
                            {/* Exercise header row */}
                            <TableRow className="bg-muted/50">
                              <TableCell
                                className="font-semibold text-sm"
                                colSpan={setColumnCount}
                              >
                                {exerciseName}
                              </TableCell>
                            </TableRow>
                            {/* Sets for this exercise */}
                            {exerciseSets.map((set, idx) => (
                              <TableRow key={set.orderIndex}>
                                <TableCell className="text-sm">
                                  {displayedSetNumber(exerciseSets, idx) === "W"
                                    ? "W · Warm-up"
                                    : displayedSetNumber(exerciseSets, idx)}
                                </TableCell>
                                <TableCell className="text-sm">
                                  {set.reps ?? "-"}
                                </TableCell>
                                <TableCell className="text-sm">
                                  {formatWeight(set.weightKg, weightUnit)}
                                </TableCell>
                                <TableCell className="text-sm">
                                  {formatSetDuration(set.durationSec)}
                                </TableCell>
                                {showSetDistance ? (
                                  <TableCell className="text-sm">
                                    {formatLoggedSetDistance(
                                      set.distanceM ?? null,
                                      set.trackingType,
                                      distanceUnit as DistanceUnit
                                    )}
                                  </TableCell>
                                ) : null}
                                <TableCell className="text-muted-foreground text-xs">
                                  {set.notes || "-"}
                                </TableCell>
                              </TableRow>
                            ))}
                          </Fragment>
                        )
                      )
                    )}
                  </TableBody>
                </Table>
              </div>
            )}
          </div>
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

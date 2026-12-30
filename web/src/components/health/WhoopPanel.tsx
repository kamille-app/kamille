import { apiUrl } from "@/lib/http/api";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";
import { toast } from "sonner";
import { startSync } from "@/components/integrations/start-sync";
import { refreshBodyWeight } from "@/components/health/refresh-body-weight";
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
import { formatAppCalendarDate } from "@/lib/datetime";
import { cn } from "@/lib/utils";

type WhoopWorkout = {
  id: string;
  sportName: string | null;
  strain: number | null;
  start: string;
  end: string | null;
};

type WhoopCycle = {
  id: string;
  localDate: string | null;
  startTime: string;
  endTime: string | null;
  strain: number | null;
  strainState: string | null;
  kilojoule: number | null;
  stepCount: number | null;
  recoveryScore: number | null;
  recoveryState: string | null;
  restingHr: number | null;
  hrvRmssd: number | null;
  sleepPerformance: number | null;
  sleepState: string | null;
  inBedMilli: number | null;
  napCount: number;
  workouts: WhoopWorkout[];
};

type WhoopSummary = {
  connected: boolean;
  status: string | null;
  lastSyncedAt: string | null;
  lastError: string | null;
  cycles: WhoopCycle[];
};

function formatScore(value: number | null, state: string | null): string {
  if (value != null && Number.isFinite(value)) {
    return String(Math.round(value));
  }
  if (state && state !== "SCORED") {
    return state.replaceAll("_", " ").toLowerCase();
  }
  return "—";
}

function formatStrain(value: number | null, state: string | null): string {
  if (value != null && Number.isFinite(value)) {
    return value.toLocaleString(undefined, {
      minimumFractionDigits: 1,
      maximumFractionDigits: 1,
    });
  }
  if (state && state !== "SCORED") {
    return state.replaceAll("_", " ").toLowerCase();
  }
  return "—";
}

function formatDuration(milli: number | null): string {
  if (milli == null || !Number.isFinite(milli) || milli < 0) {
    return "—";
  }
  const totalMinutes = Math.round(milli / 60_000);
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  if (hours === 0) {
    return `${minutes}m`;
  }
  return `${hours}h ${minutes}m`;
}

function formatKcal(kilojoule: number | null): string | null {
  if (kilojoule == null || !Number.isFinite(kilojoule)) {
    return null;
  }
  return `${Math.round(kilojoule / 4.184).toLocaleString()} kcal`;
}

function cycleTitle(cycle: WhoopCycle): string {
  return (
    formatAppCalendarDate(cycle.localDate ?? cycle.startTime) ?? "Whoop day"
  );
}

function Stat({ label, value }: { label: string; value: string }) {
  const tone =
    label === "Recovery"
      ? "text-[var(--macro-protein)]"
      : label === "Strain"
        ? "text-[var(--macro-calories)]"
        : label === "Sleep"
          ? "text-[var(--macro-fiber)]"
          : "text-foreground";
  return (
    <div className="surface-content rounded-2xl px-3 py-2.5">
      <p className="text-muted-foreground text-xs">{label}</p>
      <p className={cn("metric font-semibold text-2xl capitalize", tone)}>
        {value}
      </p>
    </div>
  );
}

export function WhoopPanel() {
  const queryClient = useQueryClient();
  const { data, isLoading, error } = useQuery<WhoopSummary>({
    queryKey: ["health", "whoop"],
    queryFn: async () => {
      const response = await fetch("/api/health/whoop");
      if (!response.ok) {
        throw new Error("Failed to load Whoop");
      }
      return response.json();
    },
  });

  const syncMutation = useMutation({
    mutationFn: () => startSync("whoop"),
    onSuccess: async ({ finished, description }) => {
      toast.success(finished ? "Whoop sync completed" : "Whoop sync started", {
        description,
      });
      await queryClient.invalidateQueries({ queryKey: ["health", "whoop"] });
      await queryClient.invalidateQueries({
        queryKey: ["integrations", "accounts"],
      });
      await refreshBodyWeight(queryClient);
    },
    onError: (syncError) => {
      toast.error("Whoop sync failed", {
        description:
          syncError instanceof Error ? syncError.message : "Sync failed",
      });
    },
  });

  const disconnectMutation = useMutation({
    mutationFn: async () => {
      const response = await fetch("/api/integrations/whoop/disconnect", {
        method: "POST",
      });
      const body = (await response.json().catch(() => ({}))) as {
        error?: string;
      };
      if (!response.ok) {
        throw new Error(body.error || "Disconnect failed");
      }
    },
    onSuccess: async () => {
      toast.success("Whoop disconnected");
      await queryClient.invalidateQueries({ queryKey: ["health", "whoop"] });
      await queryClient.invalidateQueries({
        queryKey: ["integrations", "accounts"],
      });
      await refreshBodyWeight(queryClient);
    },
    onError: (disconnectError) => {
      toast.error("Couldn't disconnect Whoop", {
        description:
          disconnectError instanceof Error
            ? disconnectError.message
            : "Disconnect failed",
      });
    },
  });

  if (isLoading) {
    return <p className="text-muted-foreground text-sm">Loading Whoop...</p>;
  }

  if (error || !data) {
    return (
      <p className="text-destructive text-sm">
        Failed to load Whoop. Please try again.
      </p>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      <div className="flex flex-col gap-3 sm:flex-row sm:items-center sm:justify-between">
        <div className="space-y-1">
          <p className="text-muted-foreground text-sm">
            Recovery, sleep, and strain stay on your account.
          </p>
          {data.lastSyncedAt ? (
            <p className="text-muted-foreground text-xs">
              Last synced <TimeAgo date={data.lastSyncedAt} fallback="never" />
            </p>
          ) : null}
          {data.lastError ? (
            <p className="text-destructive text-sm">{data.lastError}</p>
          ) : null}
        </div>
        <div className="flex flex-wrap gap-2">
          {data.connected ? (
            <Button
              disabled={syncMutation.isPending}
              onClick={() => syncMutation.mutate()}
              type="button"
            >
              {syncMutation.isPending ? (
                <>
                  <Loader2 className="mr-2 h-4 w-4 animate-spin" />
                  Syncing...
                </>
              ) : (
                "Sync"
              )}
            </Button>
          ) : (
            <Button asChild type="button">
              <a href={apiUrl("/api/integrations/whoop/connect")}>
                Connect Whoop
              </a>
            </Button>
          )}
          {data.status === "connected" || data.status === "error" ? (
            <Button
              disabled={disconnectMutation.isPending}
              onClick={() => {
                if (
                  window.confirm(
                    "Disconnect Whoop and delete the synced copy on Kamille?"
                  )
                ) {
                  disconnectMutation.mutate();
                }
              }}
              type="button"
              variant="outline"
            >
              Disconnect
            </Button>
          ) : null}
        </div>
      </div>

      {!data.connected && data.cycles.length === 0 ? (
        <Card>
          <CardHeader>
            <CardTitle>Connect Whoop</CardTitle>
            <CardDescription>
              Link your Whoop account from here or from Integrations, then sync
              the last 90 days.
            </CardDescription>
          </CardHeader>
        </Card>
      ) : null}

      {data.connected && data.cycles.length === 0 ? (
        <Card>
          <CardHeader>
            <CardTitle>No Whoop days yet</CardTitle>
            <CardDescription>
              Sync pulls recovery, sleep, strain, naps, and workouts from the
              last 90 days.
            </CardDescription>
          </CardHeader>
        </Card>
      ) : null}

      {data.cycles.map((cycle) => {
        const energy = formatKcal(cycle.kilojoule);
        const workoutNames = cycle.workouts
          .map((workout) => workout.sportName)
          .filter((name): name is string => Boolean(name));
        return (
          <Card key={cycle.id} tone="hero">
            <CardHeader>
              <div className="flex flex-wrap items-center justify-between gap-2">
                <CardTitle>{cycleTitle(cycle)}</CardTitle>
                <div className="flex flex-wrap gap-2">
                  {cycle.endTime == null ? (
                    <Badge variant="secondary">In progress</Badge>
                  ) : null}
                  {cycle.napCount > 0 ? (
                    <Badge variant="outline">
                      {cycle.napCount} {cycle.napCount === 1 ? "nap" : "naps"}
                    </Badge>
                  ) : null}
                </div>
              </div>
              {energy ? <CardDescription>{energy}</CardDescription> : null}
            </CardHeader>
            <CardContent className="space-y-4">
              <div className="grid grid-cols-2 gap-3 sm:grid-cols-4">
                <Stat
                  label="Recovery"
                  value={formatScore(cycle.recoveryScore, cycle.recoveryState)}
                />
                <Stat
                  label="Sleep"
                  value={
                    cycle.sleepPerformance == null
                      ? formatScore(null, cycle.sleepState)
                      : `${Math.round(cycle.sleepPerformance)}%`
                  }
                />
                <Stat
                  label="Strain"
                  value={formatStrain(cycle.strain, cycle.strainState)}
                />
                <Stat
                  label="Steps"
                  value={
                    cycle.stepCount == null
                      ? "—"
                      : cycle.stepCount.toLocaleString()
                  }
                />
              </div>
              <div className="grid grid-cols-2 gap-3 text-sm sm:grid-cols-4">
                <p className="text-muted-foreground">
                  In bed{" "}
                  <span className="text-foreground">
                    {formatDuration(cycle.inBedMilli)}
                  </span>
                </p>
                <p className="text-muted-foreground">
                  Resting HR{" "}
                  <span className="text-foreground">
                    {cycle.restingHr == null ? "—" : `${cycle.restingHr} bpm`}
                  </span>
                </p>
                <p className="text-muted-foreground">
                  HRV{" "}
                  <span className="text-foreground">
                    {cycle.hrvRmssd == null
                      ? "—"
                      : `${cycle.hrvRmssd.toLocaleString(undefined, { maximumFractionDigits: 1 })} ms`}
                  </span>
                </p>
              </div>
              {workoutNames.length > 0 ? (
                <p className="text-sm">
                  <span className="text-muted-foreground">Workouts </span>
                  {workoutNames.join(", ")}
                </p>
              ) : null}
            </CardContent>
          </Card>
        );
      })}
    </div>
  );
}

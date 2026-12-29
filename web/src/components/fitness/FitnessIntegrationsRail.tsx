import { useProvider } from "@/lib/integrations/availability";
import { useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { Loader2, RefreshCw, TriangleAlert } from "lucide-react";
import { useState, type ReactNode } from "react";
import { toast } from "sonner";
import { refreshBodyWeight } from "@/components/health/refresh-body-weight";
import {
  isLinkedStatus,
  serviceConnectionStatus,
} from "@/components/integrations/integration-status";
import { startSync } from "@/components/integrations/start-sync";
import { PageHeader } from "@/components/layout/PageHeader";
import { LoadFailure } from "@/components/LoadFailure";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Button } from "@/components/ui/button";
import {
  useFitnessAccounts,
  type FitnessAccount,
} from "./use-fitness-accounts";

const statusOf = (account: FitnessAccount) =>
  serviceConnectionStatus(account.providerSlug, account, true);

/** The latest time any of them synced, or null when none has yet. */
function latestSync(accounts: FitnessAccount[]): string | null {
  return accounts.reduce<string | null>(
    (latest, { lastSyncedAt }) =>
      lastSyncedAt && (!latest || Date.parse(lastSyncedAt) > Date.parse(latest))
        ? lastSyncedAt
        : latest,
    null
  );
}

/**
 * The Fitness page's title and buttons, with Sync All and when things last
 * synced. A service is named only when it has a problem; the rest about the
 * connections is on the Integrations page.
 */
export function FitnessIntegrationsRail({
  actions,
}: {
  /** The page's own buttons, shown before Sync All. */
  actions?: ReactNode;
} = {}) {
  const queryClient = useQueryClient();
  const [syncing, setSyncing] = useState(false);
  const { accounts, isError, refetch } = useFitnessAccounts();

  const connected =
    accounts?.filter((account) => account.status === "connected") ?? [];
  const available = useProvider("hevy", "strava", "whoop");
  const noneLinked =
    accounts?.every((account) => !isLinkedStatus(statusOf(account))) ?? false;

  const syncOne = async ({ providerSlug, provider }: FitnessAccount) => {
    try {
      const { finished, description } = await startSync(providerSlug);
      toast.success(
        finished
          ? `${provider.displayName} synced`
          : `${provider.displayName} sync started`,
        { description }
      );

      // Refresh accounts and fitness data
      await queryClient.invalidateQueries({
        queryKey: ["integrations", "accounts"],
      });
      await queryClient.invalidateQueries({ queryKey: ["fitness"] });
      if (providerSlug === "whoop") {
        await queryClient.invalidateQueries({ queryKey: ["health", "whoop"] });
        await refreshBodyWeight(queryClient);
      }
    } catch (error) {
      toast.error(`Couldn't sync ${provider.displayName}`, {
        description: error instanceof Error ? error.message : "Failed to sync",
      });
      // It may have been disconnected meanwhile, on another page or device.
      await queryClient.invalidateQueries({
        queryKey: ["integrations", "accounts"],
      });
    }
  };

  const syncAll = async () => {
    setSyncing(true);
    await Promise.allSettled(connected.map(syncOne));
    setSyncing(false);
  };

  const lastSync = latestSync(connected);
  let sync: ReactNode = null;
  if (connected.length > 0) {
    sync = (
      <div className="flex items-center gap-3">
        <Button
          className="gap-2"
          disabled={syncing}
          onClick={() => void syncAll()}
          size="sm"
          variant="outline"
        >
          {syncing ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <RefreshCw className="h-3.5 w-3.5" />
          )}
          Sync All
        </Button>
        <Link
          className="py-2 text-muted-foreground text-xs underline-offset-4 hover:underline"
          to="/dashboard/integrations"
        >
          {syncing ? (
            "Syncing…"
          ) : lastSync ? (
            <>
              Synced <TimeAgo date={lastSync} />
            </>
          ) : (
            "Not synced yet"
          )}
        </Link>
      </div>
    );
  } else if (available && noneLinked) {
    sync = (
      <Button asChild variant="outline">
        <Link to="/dashboard/integrations">Connect an app</Link>
      </Button>
    );
  }

  return (
    <>
      <PageHeader
        actions={
          actions || sync ? (
            <>
              {actions}
              {sync}
            </>
          ) : null
        }
        subtitle="Your workouts, routines and exercises"
        title="Fitness"
      />
      {isError && !accounts ? (
        <LoadFailure onRetry={refetch}>
          Couldn't load your connected services, so they can't be synced from
          here.
        </LoadFailure>
      ) : null}
      <ServiceProblems accounts={accounts ?? []} />
    </>
  );
}

/** One line for each service that stopped bringing things in. */
function ServiceProblems({ accounts }: { accounts: FitnessAccount[] }) {
  const problems = accounts.flatMap((account) => {
    const status = statusOf(account);
    const name = account.provider.displayName;
    if (status === "needs_reconnect") {
      return [
        {
          account,
          text: `${name} stopped syncing.`,
          action: `Reconnect ${name}`,
        },
      ];
    }
    if (status === "sync_failed") {
      return [
        {
          account,
          text: `${name}'s last sync failed.`,
          action: `Check ${name}`,
        },
      ];
    }
    return [];
  });
  if (problems.length === 0) {
    return null;
  }
  return (
    <ul className="flex flex-col gap-1 rounded-xl border border-amber-500/40 bg-amber-500/[0.07] px-3 py-2 text-sm sm:w-fit">
      {problems.map(({ account, text, action }) => (
        <li
          className="flex flex-wrap items-center gap-x-3 gap-y-1"
          key={account.id}
        >
          <span className="flex min-w-0 items-center gap-2">
            <TriangleAlert
              aria-hidden
              className="size-4 shrink-0 text-warning"
            />
            {text}
          </span>
          <Link
            className="py-1 font-medium text-primary underline-offset-4 hover:underline"
            hash={account.providerSlug}
            to="/dashboard/integrations"
          >
            {action}
          </Link>
        </li>
      ))}
    </ul>
  );
}

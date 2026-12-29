import { keepPreviousData, useInfiniteQuery } from "@tanstack/react-query";
import { Loader2 } from "lucide-react";
import { useMemo, useState } from "react";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import {
  fetchSyncHistory,
  syncHistoryKeys,
  syncPollMs,
  type SyncHistoryPage,
  type SyncHistoryRun,
} from "@/components/integrations/sync-history-api";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import { Label } from "@/components/ui/label";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { Skeleton } from "@/components/ui/skeleton";
import { Switch } from "@/components/ui/switch";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import { cn } from "@/lib/utils";

const ALL_SERVICES = "all";

const PROBLEM_TEXT_CLASS = "text-destructive";

/**
 * The person's own sync runs, newest first. By default only runs that
 * changed something, failed, or are still running; "Show all" adds the
 * rest. Polls only while a listed run is running.
 */
export function SyncHistory() {
  const [service, setService] = useState(ALL_SERVICES);
  const [showAll, setShowAll] = useState(false);
  const filter = useMemo(
    () => ({
      provider: service === ALL_SERVICES ? null : service,
      all: showAll,
    }),
    [service, showAll]
  );

  const history = useInfiniteQuery<
    SyncHistoryPage,
    Error,
    { pages: SyncHistoryPage[] },
    ReturnType<typeof syncHistoryKeys.list>,
    string | null
  >({
    queryKey: syncHistoryKeys.list(filter),
    queryFn: ({ pageParam, signal }) =>
      fetchSyncHistory(filter, pageParam, signal),
    initialPageParam: null,
    getNextPageParam: (last) => last.nextCursor,
    // While another filter loads, keep the rows and the service list.
    placeholderData: keepPreviousData,
    // Stops by itself while the tab is hidden.
    refetchInterval: (query) => {
      const running = (query.state.data?.pages ?? [])
        .flatMap((page) => page.runs)
        .filter((run) => run.status === "running")
        .map((run) => Date.now() - Date.parse(run.startedAt));
      return running.length > 0 && syncPollMs(Math.min(...running));
    },
  });

  // A refetch reloads every page in order from its fresh cursor, so a run
  // that started meanwhile cannot repeat. Keep the first copy anyway.
  const runs = useMemo(() => {
    const seen = new Set<string>();
    const out: SyncHistoryRun[] = [];
    for (const page of history.data?.pages ?? []) {
      for (const run of page.runs) {
        if (!seen.has(run.id)) {
          seen.add(run.id);
          out.push(run);
        }
      }
    }
    return out;
  }, [history.data?.pages]);

  // The first page of every filter lists the services with runs.
  const services = history.data?.pages[0]?.services ?? [];
  const loaded = history.isSuccess && !history.isPlaceholderData;
  const hasAnyRuns = services.length > 0;
  const serviceName =
    services.find((item) => item.slug === filter.provider)?.name ?? null;

  return (
    <section
      aria-labelledby="sync-history-heading"
      className="space-y-4"
      id="sync-history"
    >
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3">
        <h2 className="font-semibold text-lg" id="sync-history-heading">
          Sync history
        </h2>
        <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
          <Select onValueChange={setService} value={service}>
            <SelectTrigger
              aria-label="Filter by service"
              className="min-w-36"
              size="sm"
            >
              <SelectValue />
            </SelectTrigger>
            <SelectContent align="end">
              <SelectItem value={ALL_SERVICES}>All services</SelectItem>
              {services.map((item) => (
                <SelectItem key={item.slug} value={item.slug}>
                  {item.name}
                </SelectItem>
              ))}
            </SelectContent>
          </Select>
          <div className="flex items-center gap-2">
            <Switch
              checked={showAll}
              id="sync-history-show-all"
              onCheckedChange={setShowAll}
            />
            <Label htmlFor="sync-history-show-all">Show all</Label>
          </div>
        </div>
      </div>

      {history.isError ? (
        <p className="text-destructive text-sm">Couldn't load sync history.</p>
      ) : null}

      <div className="max-w-full max-sm:[&_[data-slot=table-container]]:overflow-x-hidden">
        <Table className="max-sm:block max-sm:max-w-full">
          <TableHeader className="hidden sm:table-header-group">
            <TableRow>
              <TableHead className="w-36">When</TableHead>
              <TableHead className="w-44">Service</TableHead>
              <TableHead>What changed</TableHead>
              <TableHead className="w-28">Status</TableHead>
            </TableRow>
          </TableHeader>
          <TableBody className="max-sm:block max-sm:max-w-full">
            {history.isPending
              ? Array.from({ length: 3 }, (_, index) => (
                  <SkeletonRow key={`history-skeleton-${index}`} />
                ))
              : null}
            {runs.map((run) => (
              <SyncHistoryRow
                key={run.id}
                run={run}
                stale={history.isPlaceholderData}
              />
            ))}
            {loaded && runs.length === 0 ? (
              <TableRow className="max-sm:block">
                <TableCell
                  className="whitespace-normal py-6 text-center text-muted-foreground max-sm:block"
                  colSpan={4}
                >
                  {emptyText({ hasAnyRuns, showAll, serviceName })}
                </TableCell>
              </TableRow>
            ) : null}
          </TableBody>
        </Table>
      </div>

      {history.hasNextPage ? (
        <Button
          disabled={history.isFetchingNextPage}
          onClick={() => {
            void history.fetchNextPage();
          }}
          size="sm"
          type="button"
          variant="outline"
        >
          {history.isFetchingNextPage ? (
            <Loader2 aria-hidden className="animate-spin" />
          ) : null}
          Show more
        </Button>
      ) : null}
    </section>
  );
}

export function emptyText({
  hasAnyRuns,
  showAll,
  serviceName,
}: {
  hasAnyRuns: boolean;
  showAll: boolean;
  serviceName: string | null;
}): string {
  if (!hasAnyRuns) {
    return "No syncs yet. Connect a service and its syncs show up here.";
  }
  if (showAll) {
    return serviceName ? `No syncs from ${serviceName} yet.` : "No syncs yet.";
  }
  return serviceName
    ? `${serviceName} synced, but nothing changed. Turn on Show all to see every sync.`
    : "Your services synced, but nothing changed. Turn on Show all to see every sync.";
}

function StatusBadge({ status }: { status: SyncHistoryRun["status"] }) {
  if (status === "running") {
    return (
      <Badge variant="secondary">
        <Loader2 aria-hidden className="animate-spin" />
        Running
      </Badge>
    );
  }
  if (status === "failed") {
    return <Badge variant="destructive">Failed</Badge>;
  }
  return <Badge variant="outline">Done</Badge>;
}

function WhatChanged({ run }: { run: SyncHistoryRun }) {
  if (run.status === "running") {
    return <span className="text-muted-foreground">Syncing…</span>;
  }
  return (
    <div className="min-w-0 space-y-0.5">
      {run.changes ? (
        <p className="break-words">{run.changes}</p>
      ) : run.status === "done" ? (
        <p className="text-muted-foreground">No changes</p>
      ) : null}
      {run.problems ? (
        <p className={cn("break-words text-xs", PROBLEM_TEXT_CLASS)}>
          {run.problems}
        </p>
      ) : null}
      {run.error ? (
        <p className={cn("break-words text-xs", PROBLEM_TEXT_CLASS)}>
          {run.error}
        </p>
      ) : null}
    </div>
  );
}

function SyncHistoryRow({
  run,
  stale,
}: {
  run: SyncHistoryRun;
  stale: boolean;
}) {
  return (
    <TableRow
      className={cn(
        "max-sm:flex max-sm:w-full max-sm:min-w-0 max-sm:max-w-full max-sm:items-start max-sm:gap-3 max-sm:py-3",
        stale && "opacity-60"
      )}
      data-status={run.status}
    >
      <TableCell className="hidden whitespace-nowrap text-muted-foreground sm:table-cell">
        <TimeAgo date={run.startedAt} />
      </TableCell>
      <TableCell className="whitespace-normal max-sm:block max-sm:min-w-0 max-sm:flex-1">
        <div className="flex min-w-0 items-start gap-3 sm:items-center">
          <ServiceLogo slug={run.provider} />
          <div className="min-w-0 flex-1">
            <span className="font-medium">{run.providerName}</span>
            {/* On a phone the change and the time sit under the name, so
                nothing scrolls sideways. */}
            <div className="text-sm sm:hidden">
              <WhatChanged run={run} />
              <p className="text-muted-foreground text-xs">
                <TimeAgo date={run.startedAt} />
              </p>
            </div>
          </div>
        </div>
      </TableCell>
      <TableCell className="hidden whitespace-normal sm:table-cell">
        <WhatChanged run={run} />
      </TableCell>
      <TableCell className="whitespace-normal max-sm:block max-sm:shrink-0">
        <StatusBadge status={run.status} />
      </TableCell>
    </TableRow>
  );
}

function SkeletonRow() {
  return (
    <TableRow className="max-sm:flex max-sm:items-center max-sm:gap-2 max-sm:py-3">
      <TableCell className="hidden sm:table-cell">
        <Skeleton className="h-5 w-20" />
      </TableCell>
      <TableCell className="max-sm:block max-sm:flex-1">
        <Skeleton className="h-8 w-32 max-sm:w-full" />
      </TableCell>
      <TableCell className="hidden sm:table-cell">
        <Skeleton className="h-5 w-48" />
      </TableCell>
      <TableCell className="max-sm:block max-sm:shrink-0">
        <Skeleton className="h-5 w-14" />
      </TableCell>
    </TableRow>
  );
}

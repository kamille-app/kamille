import { apiUrl } from "@/lib/http/api";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import { format, isSameDay } from "date-fns";
import { Bot, Ellipsis, Loader2 } from "lucide-react";
import { useMemo, useState } from "react";
import { toast } from "sonner";
import { CALENDAR_KEY } from "@/components/calendar/use-calendar";
import {
  APPLE_HEALTH_KIND,
  APPLE_HEALTH_NAME,
  AppleHealthRow,
  useAppleHealth,
} from "@/components/integrations/AppleHealthRow";
import { ServiceLogo } from "@/components/integrations/ServiceLogo";
import { ConnectDialog } from "@/components/integrations/ConnectDialog";
import { GoogleCalendarPicker } from "@/components/integrations/GoogleCalendarPicker";
import {
  refreshSyncHistory,
  refreshSyncHistorySoon,
} from "@/components/integrations/sync-history-api";
import { startSync } from "@/components/integrations/start-sync";
import { taskKeys } from "@/components/tasks/api";
import {
  disconnectCopy,
  type StravaStoredCounts,
  failureText,
  isConnectableService,
  isLinkedStatus,
  serviceConnectionStatus,
  serviceKindLabel,
  statusDot,
  statusLabel,
  waitingText,
  type ConnectionStatus,
  type StatusAccount,
} from "@/components/integrations/integration-status";
import {
  useConnectorGrants,
  type SignedInApp,
} from "@/components/settings/use-connector-grants";
import { refreshBodyWeight } from "@/components/health/refresh-body-weight";
import { TimeAgo } from "@/components/time/TimeAgo";
import { Badge } from "@/components/ui/badge";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogFooter,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import {
  DropdownMenu,
  DropdownMenuContent,
  DropdownMenuItem,
  DropdownMenuSeparator,
  DropdownMenuTrigger,
} from "@/components/ui/dropdown-menu";
import { Input } from "@/components/ui/input";
import { Skeleton } from "@/components/ui/skeleton";
import {
  Table,
  TableBody,
  TableCell,
  TableHead,
  TableHeader,
  TableRow,
} from "@/components/ui/table";
import {
  integrationDescriptions,
  type IntegrationId,
} from "@/integrations/category-config";
import type { IntegrationCategory } from "@/integrations/types";
import { cn } from "@/lib/utils";

type Provider = {
  id: string;
  slug: string;
  displayName: string;
  category: IntegrationCategory;
  authType: string;
  capabilities: {
    read: boolean;
    write: boolean;
    webhooks: boolean;
    polling: boolean;
    sync?: boolean;
    resources: string[];
  };
  websiteUrl: string | null;
  docsUrl: string | null;
  enabled?: boolean;
};

type Account = StatusAccount & {
  id: string;
  providerSlug: string;
  lastSyncedAt: string | null;
  externalAccountId?: string | null;
};

type ProvidersResponse = {
  [category: string]: Provider[];
};

type AccountsResponse = {
  accounts: Account[];
};

type ServiceRow = {
  type: "service";
  id: string;
  name: string;
  kindLabel: "Sync" | "API key";
  provider: Provider;
  account?: Account;
  status: ConnectionStatus;
};

type AppRow = {
  type: "app";
  id: string;
  name: string;
  kindLabel: "AI app";
  grant: SignedInApp;
  status: "connected";
};

type IntegrationRow = ServiceRow | AppRow;

type DisconnectTarget =
  | { type: "service"; id: string; slug: string; name: string }
  | { type: "app"; id: string; name: string };

// One line per provider. A slug with no entry has no data page, so its row
// stays inert. AI apps are not providers; they share one destination.
const INTEGRATION_DATA_PAGE = {
  hardcover: { to: "/dashboard/books" },
  hevy: { to: "/dashboard/fitness" },
  strava: { to: "/dashboard/fitness" },
  spotify: { to: "/dashboard/music" },
  todoist: { to: "/dashboard/productivity" },
  github: { to: "/dashboard/productivity", search: { tab: "github" } },
  whoop: { to: "/dashboard/health", search: { tab: "whoop" } },
} as const;

const AI_APP_DATA_PAGE = { to: "/dashboard/settings/connectors" } as const;

type IntegrationDataPage =
  | (typeof INTEGRATION_DATA_PAGE)[keyof typeof INTEGRATION_DATA_PAGE]
  | typeof AI_APP_DATA_PAGE;

function integrationDataPage(row: IntegrationRow): IntegrationDataPage | null {
  if (row.type === "app") {
    return AI_APP_DATA_PAGE;
  }
  if (!isLinkedStatus(row.status)) {
    return null;
  }
  if (!(row.provider.slug in INTEGRATION_DATA_PAGE)) {
    return null;
  }
  return INTEGRATION_DATA_PAGE[
    row.provider.slug as keyof typeof INTEGRATION_DATA_PAGE
  ];
}

const ROW_LINK_CLASS =
  "font-medium after:absolute after:inset-0 after:rounded-lg after:content-[''] focus-visible:outline-none focus-visible:after:ring-2 focus-visible:after:ring-ring focus-visible:after:ring-inset";

function IntegrationRowLink({
  page,
  name,
}: {
  page: IntegrationDataPage;
  name: string;
}) {
  if (page.to === "/dashboard/health") {
    return (
      <Link className={ROW_LINK_CLASS} search={{ tab: "whoop" }} to={page.to}>
        {name}
      </Link>
    );
  }
  if (page.to === "/dashboard/productivity") {
    return (
      <Link
        className={ROW_LINK_CLASS}
        search={"search" in page ? page.search : {}}
        to={page.to}
      >
        {name}
      </Link>
    );
  }
  switch (page.to) {
    case "/dashboard/books":
      return (
        <Link className={ROW_LINK_CLASS} to={page.to}>
          {name}
        </Link>
      );
    case "/dashboard/fitness":
      return (
        <Link className={ROW_LINK_CLASS} to={page.to}>
          {name}
        </Link>
      );
    case "/dashboard/music":
      return (
        <Link className={ROW_LINK_CLASS} to={page.to}>
          {name}
        </Link>
      );
    case "/dashboard/settings/connectors":
      return (
        <Link className={ROW_LINK_CLASS} to={page.to}>
          {name}
        </Link>
      );
    default: {
      const unhandled: never = page;
      return unhandled;
    }
  }
}

const DOT_CLASS = {
  green: "bg-emerald-500",
  amber: "bg-amber-500",
  red: "bg-red-500",
} as const;

const STATUS_TEXT_CLASS: Partial<Record<ConnectionStatus, string>> = {
  connected: "text-success",
  rate_limited: "text-warning",
  sync_failed: "text-destructive",
  needs_reconnect: "text-destructive",
  not_connected: "text-muted-foreground",
  unavailable: "text-muted-foreground",
  unknown: "text-muted-foreground",
};

function flattenProviders(data: ProvidersResponse | undefined): Provider[] {
  if (!data) {
    return [];
  }
  return Object.values(data).flat();
}

function byName(left: { name: string }, right: { name: string }): number {
  return left.name.localeCompare(right.name, undefined, {
    sensitivity: "base",
  });
}

function matchesQuery(query: string, name: string, kindLabel: string): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return true;
  }
  return (
    name.toLowerCase().includes(needle) ||
    kindLabel.toLowerCase().includes(needle)
  );
}

function descriptionFor(slug: string, name: string): string {
  if (slug in integrationDescriptions) {
    return integrationDescriptions[slug as IntegrationId];
  }
  return `Connect ${name} to sync your data with Kamille.`;
}

function formatTimestamp(value: string): string {
  return format(new Date(value), "MMM d, yyyy, h:mm a");
}

function AppLogo() {
  return (
    <span className="flex size-8 shrink-0 items-center justify-center rounded-lg bg-muted text-muted-foreground">
      <Bot aria-hidden className="size-4" />
    </span>
  );
}

function StatusIndicator({ status }: { status: ConnectionStatus }) {
  const dot = statusDot(status);
  return (
    <span
      className={cn(
        "inline-flex items-center gap-2 text-sm",
        STATUS_TEXT_CLASS[status]
      )}
    >
      {dot ? (
        <span
          aria-hidden
          className={cn("size-2 shrink-0 rounded-full", DOT_CLASS[dot])}
        />
      ) : null}
      {statusLabel(status)}
    </span>
  );
}

function rowDetail(row: IntegrationRow): string | null {
  if (row.type === "app") {
    return null;
  }
  const waiting = waitingText(row.account);
  if (waiting) {
    return waiting;
  }
  if (row.status === "sync_failed" || row.status === "needs_reconnect") {
    return failureText(row.account);
  }
  return retryText(row.account);
}

/** Such as "Liked songs couldn't be read. Kamille tries again at 5:34 PM." */
function retryText(account: Account | undefined): string | null {
  const waiting = account?.sync?.waiting;
  const at = waiting && new Date(waiting.at);
  const now = new Date();
  // The next sync after that time takes it away.
  if (!(at && at > now)) {
    return null;
  }
  // It can be up to a day away.
  const time = format(at, isSameDay(at, now) ? "h:mm a" : "MMM d 'at' h:mm a");
  return `${waiting.what} couldn't be read. Kamille tries again after ${time}.`;
}

/** The Google address behind a connected calendar. Other ids mean nothing. */
function accountAddress(row: IntegrationRow): string | null {
  return row.type === "service" && row.provider.slug === "google-calendar"
    ? (row.account?.externalAccountId ?? null)
    : null;
}

export function IntegrationsTable() {
  const queryClient = useQueryClient();
  const [query, setQuery] = useState("");
  const [connectOpen, setConnectOpen] = useState(false);
  const [selectedProvider, setSelectedProvider] = useState<Provider | null>(
    null
  );
  const [details, setDetails] = useState<IntegrationRow | null>(null);
  const [detailsOpen, setDetailsOpen] = useState(false);
  const [disconnectTarget, setDisconnectTarget] =
    useState<DisconnectTarget | null>(null);
  const [syncingSlug, setSyncingSlug] = useState<string | null>(null);

  const providersQuery = useQuery<ProvidersResponse>({
    queryKey: ["integrations", "providers"],
    queryFn: async () => {
      const response = await fetch("/api/integrations/providers");
      if (!response.ok) {
        throw new Error("Failed to fetch providers");
      }
      return response.json();
    },
  });

  const accountsQuery = useQuery<AccountsResponse>({
    queryKey: ["integrations", "accounts"],
    queryFn: async () => {
      const response = await fetch("/api/integrations/accounts");
      if (!response.ok) {
        throw new Error("Failed to fetch accounts");
      }
      return response.json();
    },
  });

  const { grantsQuery, revokeGrant } = useConnectorGrants();
  const { health: appleHealth, isError: appleHealthFailed } = useAppleHealth();

  const accountsBySlug = useMemo(() => {
    const map = new Map<string, Account>();
    for (const account of accountsQuery.data?.accounts ?? []) {
      map.set(account.providerSlug, account);
    }
    return map;
  }, [accountsQuery.data?.accounts]);

  const rows = useMemo(() => {
    const accountsLoaded = accountsQuery.isSuccess;
    const services: ServiceRow[] = flattenProviders(providersQuery.data).map(
      (provider) => {
        const account = accountsBySlug.get(provider.slug);
        return {
          type: "service" as const,
          id: provider.id,
          name: provider.displayName,
          kindLabel: serviceKindLabel(provider.authType),
          provider,
          account,
          status: serviceConnectionStatus(
            provider.slug,
            account,
            accountsLoaded,
            provider.enabled !== false
          ),
        };
      }
    );
    services.sort((left, right) => {
      const leftLinked = isLinkedStatus(left.status);
      const rightLinked = isLinkedStatus(right.status);
      if (leftLinked !== rightLinked) {
        return leftLinked ? -1 : 1;
      }
      return byName(left, right);
    });

    const apps: AppRow[] = (grantsQuery.data?.grants ?? [])
      .map((grant) => ({
        type: "app" as const,
        id: grant.id,
        name: grant.clientName,
        kindLabel: "AI app" as const,
        grant,
        status: "connected" as const,
      }))
      .sort(byName);

    return [...services, ...apps];
  }, [
    accountsBySlug,
    accountsQuery.isSuccess,
    grantsQuery.data?.grants,
    providersQuery.data,
  ]);

  const visibleRows = rows.filter((row) =>
    matchesQuery(query, row.name, row.kindLabel)
  );
  const showAppleHealth =
    appleHealth && matchesQuery(query, APPLE_HEALTH_NAME, APPLE_HEALTH_KIND);
  const servicesPending =
    providersQuery.isLoading ||
    (providersQuery.isSuccess && accountsQuery.isLoading);
  const appsPending =
    grantsQuery.isLoading && !servicesPending && query.trim().length === 0;
  const settled = !servicesPending && !grantsQuery.isLoading;
  const showNoMatches =
    settled &&
    query.trim().length > 0 &&
    visibleRows.length === 0 &&
    !showAppleHealth;
  const showNone =
    settled &&
    query.trim().length === 0 &&
    rows.length === 0 &&
    providersQuery.isSuccess &&
    grantsQuery.isSuccess;

  const handleConnect = (provider: Provider) => {
    if (!isConnectableService(provider.slug)) {
      return;
    }
    if (provider.authType === "oauth") {
      window.location.href = apiUrl(
        `/api/integrations/${provider.slug}/connect`
      );
      return;
    }
    setSelectedProvider(provider);
    setConnectOpen(true);
  };

  const refreshAfterSync = async (slug: string) => {
    await queryClient.invalidateQueries({
      queryKey: ["integrations", "accounts"],
    });
    await refreshSyncHistory(queryClient);
    if (slug === "strava") {
      await queryClient.invalidateQueries({
        queryKey: ["integrations", "strava", "status"],
      });
    }
    if (slug === "google-calendar") {
      await queryClient.invalidateQueries({ queryKey: CALENDAR_KEY });
    }
  };

  const handleSync = async (slug: string) => {
    setSyncingSlug(slug);
    refreshSyncHistorySoon(queryClient);
    try {
      const { finished, description } = await startSync(slug);
      toast.success(finished ? "Sync completed" : "Sync started", {
        description,
      });
      await refreshAfterSync(slug);
      if (slug === "whoop") {
        await queryClient.invalidateQueries({ queryKey: ["health", "whoop"] });
        await refreshBodyWeight(queryClient);
      }
      if (slug === "todoist") {
        await queryClient.invalidateQueries({ queryKey: taskKeys.all });
      }
      if (slug === "github") {
        await queryClient.invalidateQueries({ queryKey: ["github"] });
      }
    } catch (error) {
      toast.error("Sync failed", {
        description: error instanceof Error ? error.message : "Failed to sync",
      });
      // The route records the failure before it answers, so the row can
      // leave "Connected" as soon as the toast appears.
      await refreshAfterSync(slug);
    } finally {
      setSyncingSlug((current) => (current === slug ? null : current));
    }
  };

  return (
    <div className="space-y-4">
      <Input
        aria-label="Search integrations"
        onChange={(event) => setQuery(event.target.value)}
        placeholder="Search by name or kind"
        type="search"
        value={query}
      />

      {providersQuery.isError ? (
        <p className="text-destructive text-sm">
          Couldn't load services. The list below is incomplete.
        </p>
      ) : null}
      {accountsQuery.isError ? (
        <p className="text-destructive text-sm">
          Couldn't load which services are connected.
        </p>
      ) : null}
      {appleHealthFailed ? (
        <p className="text-destructive text-sm">Couldn't load Apple Health.</p>
      ) : null}
      {grantsQuery.isError ? (
        <p className="text-destructive text-sm">
          Couldn't load signed-in AI apps.
        </p>
      ) : null}

      <div className="max-w-full max-sm:[&_[data-slot=table-container]]:overflow-x-hidden">
        <Table className="max-sm:block max-sm:max-w-full">
          <TableHeader className="hidden sm:table-header-group">
            <TableRow>
              <TableHead>Service</TableHead>
              <TableHead className="w-28">Kind</TableHead>
              <TableHead className="w-44">Status</TableHead>
              <TableHead className="w-40 text-right">
                <span className="sr-only">Actions</span>
              </TableHead>
            </TableRow>
          </TableHeader>
          <TableBody className="max-sm:block max-sm:max-w-full">
            {servicesPending
              ? Array.from({ length: 5 }, (_, index) => (
                  <SkeletonRow key={`service-skeleton-${index}`} />
                ))
              : null}
            {servicesPending
              ? null
              : visibleRows.map((row) => (
                  <IntegrationTableRow
                    key={`${row.type}-${row.id}`}
                    onConnect={
                      row.type === "service"
                        ? () => handleConnect(row.provider)
                        : undefined
                    }
                    onDisconnect={() =>
                      setDisconnectTarget(
                        row.type === "service"
                          ? {
                              type: "service",
                              id: row.id,
                              slug: row.provider.slug,
                              name: row.name,
                            }
                          : { type: "app", id: row.id, name: row.name }
                      )
                    }
                    onManage={() => {
                      setDetails(row);
                      setDetailsOpen(true);
                    }}
                    onSync={
                      row.type === "service"
                        ? () => handleSync(row.provider.slug)
                        : undefined
                    }
                    row={row}
                    syncing={
                      row.type === "service" &&
                      syncingSlug === row.provider.slug
                    }
                  />
                ))}
            {showAppleHealth && !servicesPending ? (
              <AppleHealthRow health={appleHealth} />
            ) : null}
            {appsPending
              ? Array.from({ length: 2 }, (_, index) => (
                  <SkeletonRow key={`app-skeleton-${index}`} />
                ))
              : null}
            {showNoMatches ? (
              <TableRow>
                <TableCell
                  className="text-center text-muted-foreground"
                  colSpan={4}
                >
                  No matches
                </TableCell>
              </TableRow>
            ) : null}
            {showNone ? (
              <TableRow>
                <TableCell
                  className="text-center text-muted-foreground"
                  colSpan={4}
                >
                  No integration providers are currently available.
                </TableCell>
              </TableRow>
            ) : null}
          </TableBody>
        </Table>
      </div>

      <Link
        className="inline-block text-primary text-sm underline-offset-4 hover:underline"
        to="/dashboard/settings/connectors"
      >
        Connect an AI app in connector settings
      </Link>

      {selectedProvider ? (
        <ConnectDialog
          authType={selectedProvider.authType}
          onOpenChange={setConnectOpen}
          open={connectOpen}
          providerName={selectedProvider.displayName}
          providerSlug={selectedProvider.slug}
        />
      ) : null}

      <DetailsDialog
        onConnect={(provider) => {
          setDetailsOpen(false);
          handleConnect(provider);
        }}
        onOpenChange={setDetailsOpen}
        open={detailsOpen}
        // The row as it is now: a sync can end while the dialog is open.
        row={rows.find((row) => row.id === details?.id) ?? details}
      />

      <DisconnectDialog
        key={disconnectTarget?.id ?? "closed"}
        onOpenChange={(open) => {
          if (!open) {
            setDisconnectTarget(null);
          }
        }}
        open={disconnectTarget !== null}
        revokeGrant={(id) => revokeGrant.mutateAsync(id)}
        target={disconnectTarget}
      />
    </div>
  );
}

function SkeletonRow() {
  return (
    <TableRow className="max-sm:flex max-sm:items-center max-sm:gap-2 max-sm:py-3">
      <TableCell className="max-sm:block max-sm:flex-1">
        <Skeleton className="h-8 w-40 max-sm:w-full" />
      </TableCell>
      <TableCell className="hidden sm:table-cell">
        <Skeleton className="h-5 w-16" />
      </TableCell>
      <TableCell className="hidden sm:table-cell">
        <Skeleton className="h-5 w-24" />
      </TableCell>
      <TableCell className="max-sm:block max-sm:shrink-0">
        <Skeleton className="ml-auto h-8 w-28" />
      </TableCell>
    </TableRow>
  );
}

function IntegrationTableRow({
  row,
  syncing,
  onConnect,
  onManage,
  onSync,
  onDisconnect,
}: {
  row: IntegrationRow;
  syncing: boolean;
  onConnect?: () => void;
  onManage: () => void;
  onSync?: () => void;
  onDisconnect: () => void;
}) {
  const detail = rowDetail(row);
  const address = accountAddress(row);
  const website =
    row.type === "service"
      ? row.provider.websiteUrl
      : row.grant.clientUri && /^https?:\/\//.test(row.grant.clientUri)
        ? row.grant.clientUri
        : null;
  const canSync =
    row.type === "service" &&
    row.provider.capabilities.sync === true &&
    (row.status === "connected" ||
      row.status === "rate_limited" ||
      row.status === "sync_failed");
  const canDisconnect = row.type === "app" || isLinkedStatus(row.status);
  const linked =
    row.type === "app" ||
    (row.type === "service" && isLinkedStatus(row.status));
  const primaryDisabled =
    row.type === "service" &&
    (row.status === "unavailable" || row.status === "unknown");
  const primaryLabel =
    row.type === "app"
      ? "Manage"
      : row.status === "needs_reconnect"
        ? "Reconnect"
        : row.status === "not_connected" || primaryDisabled
          ? "Connect"
          : "Manage";
  const onPrimary =
    primaryLabel === "Manage"
      ? onManage
      : primaryLabel === "Connect" || primaryLabel === "Reconnect"
        ? onConnect
        : undefined;
  const page = integrationDataPage(row);

  return (
    <TableRow
      id={row.type === "service" ? row.provider.slug : undefined}
      className={cn(
        "max-sm:flex max-sm:w-full max-sm:min-w-0 max-sm:max-w-full max-sm:items-center max-sm:gap-2 max-sm:py-3",
        page && "relative cursor-pointer has-[a:focus-visible]:bg-muted/50"
      )}
    >
      <TableCell className="whitespace-normal max-sm:block max-sm:min-w-0 max-sm:flex-1">
        <div className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1">
          {row.type === "service" ? (
            <ServiceLogo slug={row.provider.slug} />
          ) : (
            <AppLogo />
          )}
          <div className="min-w-0 flex-1">
            <div className="flex flex-wrap items-center gap-2">
              {page ? (
                <IntegrationRowLink name={row.name} page={page} />
              ) : (
                <span className="font-medium">{row.name}</span>
              )}
            </div>
            {/* On a phone the status sits under the name so the buttons fit
                on the same row. The kind column only shows from sm up. */}
            <div className="sm:hidden">
              <StatusIndicator status={row.status} />
            </div>
            {address ? (
              <p className="truncate text-muted-foreground text-xs">
                {address}
              </p>
            ) : null}
            {row.type === "app" && row.grant.lastUsedAt ? (
              <p className="truncate text-muted-foreground text-xs">
                Last used <TimeAgo date={row.grant.lastUsedAt} />
              </p>
            ) : null}
            {row.type === "service" &&
            (row.status === "connected" || row.status === "rate_limited") &&
            row.account?.lastSyncedAt ? (
              <p className="truncate text-muted-foreground text-xs">
                Synced <TimeAgo date={row.account.lastSyncedAt} />
              </p>
            ) : null}
            {detail ? (
              <p className="truncate text-muted-foreground text-xs">{detail}</p>
            ) : null}
          </div>
        </div>
      </TableCell>
      <TableCell className="hidden whitespace-normal sm:table-cell">
        <Badge variant="outline">{row.kindLabel}</Badge>
      </TableCell>
      <TableCell className="hidden whitespace-normal sm:table-cell">
        <StatusIndicator status={row.status} />
      </TableCell>
      <TableCell className="relative z-10 whitespace-normal max-sm:block max-sm:shrink-0">
        <div className="relative z-10 flex w-full min-w-0 items-center justify-end gap-2">
          <Button
            aria-label={`${primaryLabel} ${row.name}`}
            disabled={primaryDisabled}
            onClick={primaryDisabled ? undefined : onPrimary}
            size="sm"
            type="button"
            variant={primaryLabel === "Manage" ? "outline" : "default"}
          >
            {primaryLabel}
          </Button>
          <DropdownMenu>
            <DropdownMenuTrigger asChild>
              <Button
                aria-label={`Actions for ${row.name}`}
                size="icon-sm"
                type="button"
                variant="outline"
              >
                <Ellipsis />
              </Button>
            </DropdownMenuTrigger>
            <DropdownMenuContent align="end">
              {linked && primaryLabel !== "Manage" ? (
                <DropdownMenuItem
                  onSelect={() => {
                    window.setTimeout(onManage, 0);
                  }}
                >
                  Details
                </DropdownMenuItem>
              ) : null}
              {canSync && onSync ? (
                <DropdownMenuItem
                  disabled={syncing}
                  onSelect={() => {
                    void onSync();
                  }}
                >
                  {syncing ? "Syncing…" : "Sync now"}
                </DropdownMenuItem>
              ) : null}
              {website ? (
                <DropdownMenuItem
                  onSelect={() =>
                    window.open(website, "_blank", "noopener,noreferrer")
                  }
                >
                  Open website
                </DropdownMenuItem>
              ) : null}
              {canDisconnect ? (
                <>
                  <DropdownMenuSeparator />
                  <DropdownMenuItem
                    onSelect={() => {
                      // Let the menu finish closing before the dialog opens.
                      // Opening it in the same turn makes Radix recurse.
                      window.setTimeout(onDisconnect, 0);
                    }}
                    variant="destructive"
                  >
                    Disconnect
                  </DropdownMenuItem>
                </>
              ) : null}
            </DropdownMenuContent>
          </DropdownMenu>
        </div>
      </TableCell>
    </TableRow>
  );
}

function DetailsDialog({
  row,
  open,
  onOpenChange,
  onConnect,
}: {
  row: IntegrationRow | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  onConnect: (provider: Provider) => void;
}) {
  return (
    <Dialog onOpenChange={onOpenChange} open={open}>
      <DialogContent>
        {row?.type === "service" ? (
          <ServiceDetails onConnect={() => onConnect(row.provider)} row={row} />
        ) : null}
        {row?.type === "app" ? (
          <AppDetails onClose={() => onOpenChange(false)} row={row} />
        ) : null}
      </DialogContent>
    </Dialog>
  );
}

function ServiceDetails({
  row,
  onConnect,
}: {
  row: ServiceRow;
  onConnect: () => void;
}) {
  const error = failureText(row.account);
  const retry = retryText(row.account);
  const address = accountAddress(row);
  const waiting = waitingText(row.account);
  const actionLabel =
    row.provider.authType === "api_key" ? "Replace API key" : "Reconnect";
  return (
    <>
      <DialogHeader>
        <DialogTitle>{row.name}</DialogTitle>
        <DialogDescription>
          {descriptionFor(row.provider.slug, row.name)}
        </DialogDescription>
      </DialogHeader>
      <dl className="space-y-3 text-sm">
        <div>
          <dt className="text-muted-foreground">Status</dt>
          <dd>
            <StatusIndicator status={row.status} />
          </dd>
        </div>
        {address ? (
          <div>
            <dt className="text-muted-foreground">Google account</dt>
            <dd className="break-words">{address}</dd>
          </div>
        ) : null}
        <div>
          <dt className="text-muted-foreground">Last synced</dt>
          <dd>
            {row.account?.lastSyncedAt ? (
              <TimeAgo date={row.account.lastSyncedAt} />
            ) : (
              "Never synced"
            )}
          </dd>
        </div>
        {retry ? (
          <div>
            <dt className="text-muted-foreground">Waiting</dt>
            <dd>{retry}</dd>
          </div>
        ) : null}
        {error ? (
          <div>
            <dt className="text-muted-foreground">Last error</dt>
            <dd className="max-h-24 overflow-y-auto break-words text-destructive">
              {error}
            </dd>
          </div>
        ) : null}
        {waiting ? (
          <div>
            <dt className="text-muted-foreground">Waiting</dt>
            <dd>{waiting}</dd>
          </div>
        ) : null}
      </dl>
      {row.provider.slug === "google-calendar" && isLinkedStatus(row.status) ? (
        <GoogleCalendarPicker />
      ) : null}
      <DialogFooter>
        <Button onClick={onConnect} type="button">
          {actionLabel}
        </Button>
      </DialogFooter>
    </>
  );
}

function AppDetails({ row, onClose }: { row: AppRow; onClose: () => void }) {
  const access = row.grant.scopes.includes("write")
    ? "Read and log"
    : "Read only";
  return (
    <>
      <DialogHeader>
        <DialogTitle>{row.name}</DialogTitle>
        <DialogDescription>Signed in to Kamille.</DialogDescription>
      </DialogHeader>
      <dl className="space-y-3 text-sm">
        <div>
          <dt className="text-muted-foreground">Access</dt>
          <dd>{access}</dd>
        </div>
        <div>
          <dt className="text-muted-foreground">Connected</dt>
          <dd>{formatTimestamp(row.grant.createdAt)}</dd>
        </div>
        <div>
          <dt className="text-muted-foreground">Last used</dt>
          <dd>
            {row.grant.lastUsedAt
              ? formatTimestamp(row.grant.lastUsedAt)
              : "Never used"}
          </dd>
        </div>
      </dl>
      <DialogFooter>
        <Link
          className="inline-flex h-9 items-center justify-center rounded-full px-4 text-primary text-sm underline-offset-4 hover:underline"
          onClick={onClose}
          to="/dashboard/settings/connectors"
        >
          Connector settings
        </Link>
      </DialogFooter>
    </>
  );
}

function DisconnectDialog({
  target,
  open,
  onOpenChange,
  revokeGrant,
}: {
  target: DisconnectTarget | null;
  open: boolean;
  onOpenChange: (open: boolean) => void;
  revokeGrant: (id: string) => Promise<unknown>;
}) {
  const queryClient = useQueryClient();
  const [pending, setPending] = useState(false);
  const [failure, setFailure] = useState<string | null>(null);
  const isStrava = target?.type === "service" && target.slug === "strava";
  const stravaStored = useQuery<StravaStoredCounts>({
    queryKey: ["integrations", "strava", "stored"],
    queryFn: async () => {
      const response = await fetch("/api/integrations/strava/stored");
      if (!response.ok) {
        throw new Error("Could not count Strava activities");
      }
      return response.json();
    },
    enabled: open && isStrava,
    staleTime: 0,
  });
  const copy = target
    ? disconnectCopy(target, isStrava ? (stravaStored.data ?? null) : null)
    : null;

  const confirm = async () => {
    if (!target) {
      return;
    }
    setPending(true);
    setFailure(null);
    try {
      if (target.type === "app") {
        await revokeGrant(target.id);
      } else {
        const response = await fetch(
          `/api/integrations/disconnect/${target.slug}`,
          { method: "POST" }
        );
        if (!response.ok) {
          const body = (await response.json().catch(() => ({}))) as {
            error?: string;
          };
          throw new Error(body.error || "Disconnect failed");
        }
        toast.success(`${target.name} disconnected`);
        await queryClient.invalidateQueries({
          queryKey: ["integrations", "accounts"],
        });
        if (target.slug === "strava") {
          // Disconnecting erases every Strava activity.
          await queryClient.invalidateQueries();
        }
        if (target.slug === "google-calendar") {
          // Disconnecting deletes every stored event.
          queryClient.removeQueries({ queryKey: CALENDAR_KEY });
        }
        if (target.slug === "github") {
          // Disconnecting deletes every stored GitHub count.
          await queryClient.invalidateQueries({ queryKey: ["github"] });
        }
        if (target.slug === "whoop") {
          // Disconnecting deletes Whoop's cycles and its weight rows.
          await queryClient.invalidateQueries({
            queryKey: ["health", "whoop"],
          });
          await refreshBodyWeight(queryClient);
        }
      }
      onOpenChange(false);
    } catch (error) {
      const message =
        error instanceof Error ? error.message : "Disconnect failed";
      setFailure(message);
      if (target.type === "service") {
        toast.error(`Couldn't disconnect ${target.name}`, {
          description: message,
        });
      }
    } finally {
      setPending(false);
    }
  };

  return (
    <Dialog
      onOpenChange={(next) => {
        if (pending) {
          return;
        }
        if (!next) {
          setFailure(null);
        }
        onOpenChange(next);
      }}
      open={open}
    >
      <DialogContent>
        <DialogHeader>
          <DialogTitle>{copy?.title ?? "Disconnect?"}</DialogTitle>
          <DialogDescription>{copy?.body}</DialogDescription>
        </DialogHeader>
        {failure ? (
          <p className="text-destructive text-sm" role="alert">
            {failure}
          </p>
        ) : null}
        <DialogFooter>
          <Button
            disabled={pending}
            onClick={() => onOpenChange(false)}
            type="button"
            variant="outline"
          >
            Cancel
          </Button>
          <Button
            disabled={
              pending || !target || (isStrava && stravaStored.isPending)
            }
            onClick={() => void confirm()}
            type="button"
            variant="destructive"
          >
            {pending ? (
              <>
                <Loader2 className="animate-spin" />
                Disconnecting…
              </>
            ) : (
              "Disconnect"
            )}
          </Button>
        </DialogFooter>
      </DialogContent>
    </Dialog>
  );
}

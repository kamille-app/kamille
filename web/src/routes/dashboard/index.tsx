import { useProvider } from "@/lib/integrations/availability";
import { createFileRoute } from "@tanstack/react-router";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { LoadFailure } from "@/components/LoadFailure";
import { WeekHome } from "@/components/dashboard/WeekHome";
import { RecentMedia } from "@/components/dashboard/RecentMedia";
import {
  DashboardHome,
  dashboardPrompts,
} from "@/components/dashboard/DashboardHome";
import { DocumentTitle } from "@/components/layout/DocumentTitle";
import { PageHeader } from "@/components/layout/PageHeader";
import { useAuth } from "@/lib/auth/use-auth";
import { realCalendarDate } from "@/lib/dates/calendar-date";

export const Route = createFileRoute("/dashboard/")({
  validateSearch: (search: Record<string, unknown>): { week?: string } => {
    const week =
      typeof search.week === "string" ? realCalendarDate(search.week) : null;
    return week ? { week } : {};
  },
  component: DashboardPage,
});

type AccountsResponse = {
  accounts: Array<{
    id: string;
    providerSlug: string;
    status: string;
  }>;
};

function DashboardPage() {
  const { week } = Route.useSearch();
  const anyProvider = useProvider();
  const { user, isLoading: authLoading } = useAuth();
  const queryClient = useQueryClient();

  const { data: accountsData, isLoading: accountsLoading } =
    useQuery<AccountsResponse>({
      queryKey: ["integrations", "accounts"],
      queryFn: async () => {
        const response = await fetch("/api/integrations/accounts");
        if (!response.ok) {
          // Not an empty list: this answer is kept, and shared with pages
          // that would take it for "nothing is connected".
          throw new Error("Failed to fetch accounts");
        }
        return response.json();
      },
      retry: false,
      // Only whether anything is connected shows here. Connecting and
      // disconnecting invalidate it, or load the page again. "Nothing yet"
      // is never kept: it may be connected on another device.
      staleTime: (query) =>
        query.state.data?.accounts.length ? 5 * 60_000 : 0,
      enabled: !authLoading && !!user,
    });

  if (authLoading) {
    return (
      <div className="flex flex-1 flex-col gap-6">
        <DocumentTitle parts={["Dashboard"]} />
        <PageHeader
          subtitle="Training, food, and recovery for this week"
          title="Dashboard"
        />
        <p className="text-muted-foreground text-sm">Loading...</p>
      </div>
    );
  }

  const prompts = dashboardPrompts({
    // Unknown after a failure too, which is no reason to say "connect one".
    accountsLoading: !accountsData,
    hasIntegrations: (accountsData?.accounts.length ?? 0) > 0,
    username: user?.username,
    image: user?.image,
  });

  return (
    <DashboardHome
      media={<RecentMedia enabled={!accountsLoading && !!user} />}
      notice={
        !user || accountsLoading || accountsData ? null : (
          <LoadFailure
            onRetry={() =>
              queryClient.refetchQueries({
                queryKey: ["integrations", "accounts"],
                exact: true,
              })
            }
          >
            Couldn't load your connected services.
          </LoadFailure>
        )
      }
      showIntegrations={anyProvider && prompts.showIntegrations}
      showProfile={prompts.showProfile}
      week={<WeekHome week={week} />}
    />
  );
}

import { queryOptions } from "@tanstack/react-query";
import { timeZoneCheckedThisLoad } from "@/components/layout/TimeZoneSync";
import { watchBootstrap } from "./account-channel";
import type { DashboardUser } from "./dashboard-bootstrap";

export type AuthQueryResult =
  | (DashboardUser & {
      storedTimeZone?: string | null;
      availableProviders?: string[];
      demo?: boolean;
    })
  | null;

export const authQueryOptions = () =>
  queryOptions<AuthQueryResult>({
    queryKey: ["user"],
    enabled: typeof window !== "undefined",
    // If the dashboard loader ran first, its answer is already here.
    // Focus, invalidation and subsequent navigations still check afresh.
    refetchOnMount: (query) => query.state.isInvalidated,
    queryFn: async ({ client, signal }): Promise<AuthQueryResult> => {
      watchBootstrap(client);
      const { fetchDashboardBootstrap } = await import("./dashboard-bootstrap");
      signal.throwIfAborted();
      // Publish an account change immediately. The switch invalidates the
      // dashboard, whose next check must read the new account's zone.
      const current = client.getQueryData<AuthQueryResult>(["user"]);
      return fetchDashboardBootstrap(
        signal,
        !!current && timeZoneCheckedThisLoad(current.id)
      );
    },
  });

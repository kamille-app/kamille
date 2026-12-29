import { useQuery } from "@tanstack/react-query";
import type { StatusAccount } from "@/components/integrations/integration-status";

const UNAUTHORIZED = 401;

export type FitnessAccount = StatusAccount & {
  id: string;
  providerSlug: string;
  lastSyncedAt: string | null;
  settings?: unknown;
  provider: {
    slug: string;
    displayName: string;
    category: string;
  };
};

/** Services that bring in what the Fitness page shows. */
const FITNESS_SERVICES: readonly string[] = ["hevy", "strava", "whoop"];

/** The account's Hevy, Strava and Whoop connections, whatever their state. */
export function useFitnessAccounts() {
  const query = useQuery<{ accounts: FitnessAccount[] }>({
    queryKey: ["integrations", "accounts"],
    queryFn: async () => {
      const response = await fetch("/api/integrations/accounts");
      if (!response.ok) {
        const errorText = await response
          .text()
          .catch(() => response.statusText);
        if (response.status === UNAUTHORIZED) {
          throw new Error("Authentication required. Please log in.");
        }
        throw new Error(`Failed to fetch accounts: ${errorText}`);
      }
      return response.json();
    },
    retry: (failureCount, error) => {
      // Don't retry on 401 (auth errors)
      if (error instanceof Error && error.message.includes("Authentication")) {
        return false;
      }
      // Retry up to 2 times for other errors
      return failureCount < 2;
    },
  });
  return {
    ...query,
    /** Undefined until they are known. */
    accounts: query.data?.accounts.filter((account) =>
      FITNESS_SERVICES.includes(account.providerSlug)
    ),
  };
}

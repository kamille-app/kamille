import {
  type QueryClient,
  queryOptions,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useMatch } from "@tanstack/react-router";
import { useEffect, useState } from "react";
import type { DistanceUnit } from "@/lib/fitness/distance";
import type { ElevationUnit } from "@/lib/fitness/elevation";
import {
  hydrateFitnessPreferences,
  ownFitnessUnits,
  type UnitPreferenceStorage,
} from "@/lib/fitness/unit-preferences";
import type { WeightUnit } from "@/lib/fitness/weight";

export type FitnessPreferences = {
  fitnessWeightUnit: WeightUnit;
  fitnessDistanceUnit: DistanceUnit;
  fitnessElevationUnit: ElevationUnit;
};

export const DEFAULT_FITNESS_PREFERENCES: FitnessPreferences = {
  fitnessWeightUnit: "kg",
  fitnessDistanceUnit: "km",
  fitnessElevationUnit: "m",
};

function browserStorage(): UnitPreferenceStorage | null {
  if (typeof window === "undefined") {
    return null;
  }
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

/**
 * Who is signed in, from the app's own lookup, waiting for one on its way.
 * Null is "not known": a lookup that failed answers the same as signed out.
 */
async function signedInUserId(client: QueryClient): Promise<string | null> {
  const lookup = client
    .getQueryCache()
    .find<{ id: string } | null>({ queryKey: ["user"] });
  try {
    const known = lookup?.state.data;
    const user = known === undefined ? await lookup?.fetch() : known;
    return user?.id ?? null;
  } catch {
    return null;
  }
}

const QUERY_KEY = ["fitness-preferences"];

/** Shows this account's stored units until the server's arrive. */
function showOwnUnits(client: QueryClient, userId: string | null): void {
  const own = ownFitnessUnits(browserStorage(), userId);
  if (own && client.getQueryData(QUERY_KEY) === undefined) {
    // Dated long ago: it does not count as an answer.
    client.setQueryData(QUERY_KEY, own, { updatedAt: 0 });
  }
}

/**
 * Whether the server answered the last read. Without it the units are this
 * browser's own copy, and must not be kept.
 */
let confirmed = false;

export async function fetchFitnessPreferences({
  client,
}: {
  client: QueryClient;
}): Promise<FitnessPreferences> {
  const userId = signedInUserId(client);
  void userId.then((id) => showOwnUnits(client, id));
  let failed = false;
  const units = await hydrateFitnessPreferences({
    storage: browserStorage(),
    userId,
    fetchImpl: async (input, init) => {
      try {
        const response = await fetch(input, init);
        failed ||= !response.ok;
        return response;
      } catch (error) {
        failed = true;
        throw error;
      }
    },
  });
  confirmed = !failed;
  return units;
}

/**
 * One answer for the whole app. A failed read keeps the units already loaded,
 * so what is on screen does not change to another unit.
 */
export const fitnessPreferencesQuery = queryOptions({
  queryKey: QUERY_KEY,
  queryFn: fetchFitnessPreferences,
  retry: false,
  // A change made in this tab shows at once (Settings invalidates this key);
  // one made elsewhere shows within five minutes.
  staleTime: () => (confirmed ? 5 * 60_000 : 0),
});

export function useFitnessPreferences() {
  return useQuery(fitnessPreferencesQuery);
}

/**
 * For pages where numbers are typed: asked for each time one opens, however
 * long other pages keep the answer.
 */
export function useFreshFitnessPreferences() {
  return useQuery({ ...fitnessPreferencesQuery, staleTime: 0 });
}

export type EntryUnits = { weight: WeightUnit; distance: DistanceUnit };

/**
 * The units of numbers typed on a page, null until they are known. They follow
 * the account's until `lock`, to be called on the first edit: from then on what
 * is typed was meant in the units shown at that moment.
 */
export function useEntryUnits(): {
  units: EntryUnits | null;
  failed: boolean;
  lock: () => void;
} {
  const client = useQueryClient();
  const { data, isError } = useFreshFitnessPreferences();
  const [locked, setLocked] = useState<EntryUnits | null>(null);
  // The page came with its account, so a lookup that hangs as well does not
  // keep the stored units from showing.
  const pageUserId = useMatch({
    from: "/dashboard",
    shouldThrow: false,
    select: (match) => match.loaderData?.user.id ?? null,
  });
  const unknown = data === undefined;
  useEffect(() => {
    if (unknown) {
      const user = client.getQueryData<{ id: string } | null>(["user"]);
      showOwnUnits(client, user?.id ?? pageUserId ?? null);
    }
  }, [unknown, pageUserId, client]);
  const units =
    locked ??
    (data
      ? { weight: data.fitnessWeightUnit, distance: data.fitnessDistanceUnit }
      : null);
  return {
    units,
    failed: isError && units === null,
    lock: () => setLocked((before) => before ?? units),
  };
}

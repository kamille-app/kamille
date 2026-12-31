import {
  queryOptions,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { toast } from "sonner";
import {
  type Change,
  type SharedTravel,
  type Travel,
  withChange,
} from "./model";
import { loadWorld } from "./world";

export type FoundPlace = {
  name: string;
  /** The state and country in words, such as "Vermont, United States". */
  region: string | null;
  latitude: number;
  longitude: number;
  country: string | null;
  stateGeonamesId: number | null;
};

async function ask(path: string, init?: RequestInit): Promise<Response> {
  const response = await fetch(`/api/travel${path}`, init);
  if (response.ok) return response;
  const answer = (await response.json().catch(() => null)) as {
    error?: string;
  } | null;
  throw new Error(answer?.error ?? `The request failed (${response.status})`);
}
const read = async <T>(path: string) => (await (await ask(path)).json()) as T;

const travelQuery = queryOptions({
  queryKey: ["travel"],
  queryFn: () => read<Travel>(""),
});
export const useTravel = () => useQuery(travelQuery);

/** The shapes don't change while the page is open. */
export const useWorld = () =>
  useQuery({
    queryKey: ["travel-world"],
    queryFn: loadWorld,
    staleTime: Number.POSITIVE_INFINITY,
    structuralSharing: false,
  });

export const useSharedTravel = (username: string) =>
  useQuery({
    queryKey: ["travel-shared", username],
    queryFn: () =>
      read<SharedTravel>(`/people/${encodeURIComponent(username)}`),
  });

export const usePlaceSearch = (text: string) =>
  useQuery({
    queryKey: ["travel-search", text],
    queryFn: async () =>
      (
        await read<{ places: FoundPlace[] }>(
          `/search?${new URLSearchParams({ q: text })}`
        )
      ).places,
    enabled: text.length >= 2,
    staleTime: 5 * 60_000,
  });

const put = (body?: unknown): RequestInit => ({
  method: "PUT",
  ...(body === undefined
    ? {}
    : {
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify(body),
      }),
});

async function send(change: Change): Promise<void> {
  switch (change.do) {
    case "save": {
      const { id, ...place } = change.place;
      await ask(`/places/${id}`, put(place));
      return;
    }
    case "remove":
      await ask(`/places/${change.id}`, { method: "DELETE" });
      return;
    case "mark":
      await ask(
        `/marks/${change.code}`,
        change.on ? put() : { method: "DELETE" }
      );
      return;
    case "share":
      await ask("/sharing", put({ visibility: change.visibility }));
  }
}

const KEY = ["travel-change"];

/**
 * Changes the map at once and saves behind it, one change after the other.
 * The answer says whether it was saved; a failure is also shown.
 */
export function useChangeTravel(): (change: Change) => Promise<boolean> {
  const queryClient = useQueryClient();
  const { queryKey } = travelQuery;
  const { mutateAsync } = useMutation({
    mutationKey: KEY,
    scope: { id: "travel" },
    mutationFn: send,
    onMutate: async (change) => {
      // An answer from before the change would undo it on the page.
      await queryClient.cancelQueries({ queryKey });
      queryClient.setQueryData(
        queryKey,
        (travel) => travel && withChange(travel, change)
      );
    },
    onError: (error) => void toast.error(error.message),
    onSettled: () => {
      // The last one looks at what is saved, also after one that failed.
      if (queryClient.isMutating({ mutationKey: KEY }) === 1) {
        void queryClient.invalidateQueries({ queryKey });
        void queryClient.invalidateQueries({ queryKey: ["travel-shared"] });
      }
    },
  });
  return (change) =>
    mutateAsync(change).then(
      () => true,
      () => false
    );
}

import {
  type QueryClient,
  useMutation,
  useQueryClient,
} from "@tanstack/react-query";
import { useRef } from "react";
import { toast } from "sonner";
import { nutritionFetch, type LogEntry } from "@/components/nutrition/types";
import { saveFailure } from "@/lib/lost-answer";
import { outbox } from "@/lib/outbox/outbox";

/** Everything on the page that is read from the food log. */
const FROM_THE_LOG = [
  "nutrition-day",
  "nutrition-week",
  "nutrition-entries",
  "nutrition-fluid",
  "nutrition-recents",
  "nutrition-usual",
  "nutrition-search",
  "nutrition-recipe-foods",
  "nutrition-custom-foods",
  "nutrition-strategy",
  "weekly-goals",
];

/** Resolves once the day on the page is up to date. */
export async function refreshFoodLog(queryClient: QueryClient) {
  const [day] = FROM_THE_LOG.map((key) =>
    queryClient.invalidateQueries({ queryKey: [key] })
  );
  await day;
}

export function postJson<T>(url: string, body: unknown): Promise<T> {
  return nutritionFetch<T>(url, {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(body),
  });
}

async function undo(queryClient: QueryClient, ids: string[]) {
  try {
    await postJson("/api/nutrition/entries/remove", { ids });
    toast.success(ids.length === 1 ? "Food removed" : "Foods removed");
  } catch (error) {
    toast.error((error as Error).message);
  }
  await refreshFoodLog(queryClient);
}

export type EntryBatch = {
  url: string;
  /** Carries the ids of the new entries, so that sending it again adds none. */
  body: unknown;
  /** "Added 3 foods to 8 AM". */
  done: string;
  /** Lets it wait here until there is a connection, shown like this. */
  waiting?: { title: string; note: string; day: string };
};

/**
 * Logs several entries in one request, all or none, with one Undo for them.
 * A second tap before the answer sends nothing.
 */
export function useLogBatch(onLogged?: () => void) {
  const queryClient = useQueryClient();
  const sending = useRef(false);
  const mutation = useMutation({
    networkMode: "always",
    mutationFn: ({ url, body, waiting }: EntryBatch) =>
      waiting
        ? outbox.submit<{ entries: LogEntry[] }>({
            kind: "food",
            url,
            body: body as Record<string, unknown>,
            ...waiting,
          })
        : postJson<{ entries: LogEntry[] }>(url, body).then((data) => ({
            state: "sent" as const,
            data,
          })),
    onSuccess: async (result, { done }) => {
      if (result.state === "waiting") {
        onLogged?.();
        return;
      }
      const { entries } = result.data;
      await refreshFoodLog(queryClient);
      const ids = entries.map(({ id }) => id);
      toast.success(done, {
        action: { label: "Undo", onClick: () => void undo(queryClient, ids) },
      });
      onLogged?.();
    },
    onError: (error: Error) => {
      toast.error(
        saveFailure(
          error,
          "the food was logged",
          "the day before you log it again"
        )
      );
      void refreshFoodLog(queryClient);
    },
    onSettled: () => {
      sending.current = false;
    },
  });
  return {
    pending: mutation.isPending,
    send: (batch: EntryBatch) => {
      if (!sending.current) {
        sending.current = true;
        mutation.mutate(batch);
      }
    },
  };
}

export const countFoods = (count: number) =>
  count === 1 ? "1 food" : `${count} foods`;

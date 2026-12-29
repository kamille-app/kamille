import { useMutation, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { refreshFoodLog } from "@/components/nutrition/log-batch";
import { nutritionFetch, type LogEntry } from "@/components/nutrition/types";

/** Everything that shows the food log, and what Add food remembers of it. */
export function useRefreshFoodLog() {
  const queryClient = useQueryClient();
  return () => refreshFoodLog(queryClient);
}

/** Long enough to read the name and reach the button. */
const UNDO_MS = 8000;

/**
 * Deletes a logged food, with Undo in the message that says so. `onDeleted`
 * runs before the day loads again without the food.
 */
export function useDeleteEntry(onDeleted: () => void) {
  const refresh = useRefreshFoodLog();
  const restore = useMutation({
    mutationFn: (entry: LogEntry) =>
      nutritionFetch(`/api/nutrition/entries/${entry.id}/restore`, {
        method: "POST",
      }),
    onSuccess: refresh,
    onError: (_error, entry) =>
      toast.error(`Couldn't bring back ${entry.foodName}. Try again.`, {
        action: { label: "Undo", onClick: () => restore.mutate(entry) },
      }),
  });
  return useMutation({
    mutationFn: (entry: LogEntry) =>
      nutritionFetch(`/api/nutrition/entries/${entry.id}`, {
        method: "DELETE",
      }),
    onSuccess: async (_result, entry) => {
      onDeleted();
      toast.success(`${entry.foodName} deleted`, {
        action: { label: "Undo", onClick: () => restore.mutate(entry) },
        duration: UNDO_MS,
      });
      await refresh();
    },
    onError: (error: Error) => toast.error(error.message),
  });
}

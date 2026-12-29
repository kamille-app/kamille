import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { taskKeys, tasksFetch } from "@/components/tasks/api";
import { DEFAULT_TASK_DISPLAY, type TaskDisplay } from "@/lib/tasks/display";

/** A view's saved Display choices, as the server sends them. */
export type SavedViewOptions = TaskDisplay & {
  viewKey: string;
  version: number;
};

export function useViewOptionsList() {
  return useQuery({
    queryKey: taskKeys.viewOptions,
    queryFn: async () =>
      (
        await tasksFetch<{ viewOptions: SavedViewOptions[] }>(
          "/api/tasks/view-options"
        )
      ).viewOptions,
    staleTime: 60_000,
  });
}

/**
 * One view's Display choices and a setter that shows the change at once
 * and saves it. Defaults until the saved choices load; nothing is saved
 * before that.
 */
export function useViewDisplay(
  viewKey: string
): [TaskDisplay, (next: TaskDisplay) => void] {
  const queryClient = useQueryClient();
  const list = useViewOptionsList();
  const saved = list.data?.find((row) => row.viewKey === viewKey);
  const display: TaskDisplay = saved
    ? {
        groupedBy: saved.groupedBy,
        sortedBy: saved.sortedBy,
        sortOrder: saved.sortOrder,
        showCompleted: saved.showCompleted,
        priority: saved.priority,
        label: saved.label,
      }
    : DEFAULT_TASK_DISPLAY;

  const mutationKey = [...taskKeys.viewOptions, viewKey];
  const save = useMutation({
    mutationKey,
    mutationFn: (next: TaskDisplay) =>
      tasksFetch<{ viewOptions: SavedViewOptions }>("/api/tasks/view-options", {
        method: "PUT",
        body: { viewKey, ...next },
      }),
    onMutate: async (next) => {
      await queryClient.cancelQueries({ queryKey: taskKeys.viewOptions });
      const previous = queryClient.getQueryData<SavedViewOptions[]>(
        taskKeys.viewOptions
      );
      queryClient.setQueryData<SavedViewOptions[]>(
        taskKeys.viewOptions,
        (rows = []) => {
          const row = rows.find((r) => r.viewKey === viewKey);
          const updated = {
            ...row,
            viewKey,
            version: row?.version ?? 0,
            ...next,
          };
          return row
            ? rows.map((r) => (r.viewKey === viewKey ? updated : r))
            : [...rows, updated];
        }
      );
      return { previous };
    },
    onError: (error, _next, context) => {
      queryClient.setQueryData(taskKeys.viewOptions, context?.previous);
      toast.error(error.message || "Couldn't save the display options");
    },
    onSuccess: ({ viewOptions }) => {
      // A later change is still saving: keep showing it.
      if (queryClient.isMutating({ mutationKey }) > 1) {
        return;
      }
      queryClient.setQueryData<SavedViewOptions[]>(
        taskKeys.viewOptions,
        (rows = []) =>
          rows.some((r) => r.viewKey === viewKey)
            ? rows.map((r) => (r.viewKey === viewKey ? viewOptions : r))
            : [...rows, viewOptions]
      );
    },
  });

  const setDisplay = (next: TaskDisplay) => {
    // Every save writes all of the view's choices, so saving on top of the
    // defaults would wipe the ones that did not load.
    if (!list.data) {
      toast.error("Your display options haven't loaded yet. Try again.");
      void list.refetch();
      return;
    }
    save.mutate(next);
  };

  return [display, setDisplay];
}

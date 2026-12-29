import { useQueryClient } from "@tanstack/react-query";
import { useCallback, useRef, useState } from "react";
import { toast } from "sonner";
import {
  isVersionConflict,
  refreshTasks,
  type TaskPatch,
  taskApi,
  taskKeys,
} from "@/components/tasks/api";
import type { TaskItem } from "@/lib/tasks/types";

/** Task fields as the task shows them, such as `{ priority: 4 }`. */
export type TaskFields = Partial<TaskItem>;

type Pending = Record<string, { value: unknown; token: number }>;

/**
 * Saves task details the way Todoist does: each change on its own, as soon
 * as it's made.
 *
 * - A change shows at once and goes back if its save fails.
 * - Saves run one at a time, each sends only what changed and the newest
 *   version the server has given, so quick edits in a row (and subtask
 *   ticks that refetch the task) don't conflict.
 * - When the version moved on in the background (a Todoist push or pull),
 *   the task is read again. If the fields being saved are still what this
 *   person changed them from, the save goes again, once, with the new
 *   version. If one of them really changed, the save fails.
 * - A failed save shows its error and rejects, so the caller can keep what
 *   was typed.
 */
export function useTaskSaver(task: TaskItem) {
  const queryClient = useQueryClient();
  // The newest version seen for each task, from a refetch or a save.
  const versions = useRef(new Map<string, number>());
  const known = versions.current.get(task.id);
  if (known === undefined || task.version > known) {
    versions.current.set(task.id, task.version);
  }
  const queue = useRef<Promise<unknown>>(Promise.resolve());
  const tokens = useRef(0);
  const [pending, setPendingState] = useState<Record<string, Pending>>({});
  const pendingRef = useRef(pending);
  const setPending = (
    update: (current: Record<string, Pending>) => Record<string, Pending>
  ) => {
    pendingRef.current = update(pendingRef.current);
    setPendingState(pendingRef.current);
  };

  const mine = pending[task.id];
  const shown: TaskItem = mine
    ? {
        ...task,
        ...Object.fromEntries(
          Object.entries(mine).map(([key, entry]) => [key, entry.value])
        ),
      }
    : task;
  const shownRef = useRef(shown);
  shownRef.current = shown;

  const save = useCallback(
    (
      taskId: string,
      patch: TaskPatch,
      /** How the change looks on the task until the server answers. */
      shows: TaskFields,
      /** What the changed fields said before; the shown values by default. */
      from?: TaskFields
    ): Promise<TaskItem> => {
      const keys = Object.keys(shows) as (keyof TaskItem)[];
      const before: TaskFields =
        from ??
        (shownRef.current.id === taskId
          ? Object.fromEntries(keys.map((key) => [key, shownRef.current[key]]))
          : {});
      const token = ++tokens.current;
      setPending((current) => {
        const entries = { ...current[taskId] };
        for (const key of keys) {
          entries[key] = { value: shows[key], token };
        }
        return { ...current, [taskId]: entries };
      });
      const settle = () =>
        setPending((current) => {
          const entries = { ...current[taskId] };
          for (const key of keys) {
            if (entries[key]?.token === token) {
              delete entries[key];
            }
          }
          const next = { ...current };
          if (Object.keys(entries).length === 0) {
            delete next[taskId];
          } else {
            next[taskId] = entries;
          }
          return next;
        });

      const send = async () => {
        const { task: saved } = await taskApi.updateTask(taskId, {
          ...patch,
          expectedVersion: versions.current.get(taskId),
        });
        return saved;
      };
      const run = async () => {
        try {
          let saved: TaskItem;
          try {
            saved = await send();
          } catch (error) {
            if (!(
              isVersionConflict(error) &&
              keys.length > 0 &&
              keys.every((key) => key in before)
            )) {
              throw error;
            }
            const fresh = await taskApi.getTask(taskId);
            versions.current.set(taskId, fresh.version);
            queryClient.setQueryData(taskKeys.item(taskId), fresh);
            const untouched = keys.every((key) =>
              sameValue(fresh[key], before[key])
            );
            if (!untouched) {
              throw error;
            }
            saved = await send();
          }
          versions.current.set(taskId, saved.version);
          queryClient.setQueryData(taskKeys.item(taskId), saved);
          settle();
          void refreshTasks(queryClient);
          return saved;
        } catch (error) {
          settle();
          // A retry goes out with whatever version the server has now.
          void queryClient.invalidateQueries({
            queryKey: taskKeys.item(taskId),
          });
          toast.error(
            error instanceof Error ? error.message : "Couldn't save the task"
          );
          throw error;
        }
      };
      const next = queue.current.then(run, run);
      queue.current = next.catch(() => undefined);
      return next;
    },
    [queryClient]
  );

  return { shown, save };
}

/** Whether two field values are the same, whatever their keys' order. */
export function sameValue(a: unknown, b: unknown): boolean {
  return stable(a ?? null) === stable(b ?? null);
}

function stable(value: unknown): string {
  return JSON.stringify(value, (_key, inner: unknown) =>
    inner && typeof inner === "object" && !Array.isArray(inner)
      ? Object.fromEntries(
          Object.entries(inner as Record<string, unknown>).sort(([x], [y]) =>
            x.localeCompare(y)
          )
        )
      : inner
  );
}

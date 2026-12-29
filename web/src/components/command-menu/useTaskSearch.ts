import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import { tasksFetch } from "@/components/tasks/api";
import { normalizeTaskQuery, type TaskSearchHit } from "@/lib/tasks/search";

/** A result with its task's name as plain text, on one line. */
export type NamedTaskHit = TaskSearchHit & { name: string };

/** How long typing has to pause before tasks are searched. */
export const TASK_SEARCH_DELAY = 150;

/**
 * Open tasks matching what's typed in the command menu, searched on the
 * server once typing pauses. `searchable` is false for a query too short to
 * search; the last results stay up while the next ones load.
 */
export function useTaskSearch(query: string, enabled: boolean) {
  const normalized = normalizeTaskQuery(query);
  const [settled, setSettled] = useState(normalized);
  useEffect(() => {
    const timer = window.setTimeout(
      () => setSettled(normalized),
      TASK_SEARCH_DELAY
    );
    return () => window.clearTimeout(timer);
  }, [normalized]);

  const searchable = enabled && normalized !== null;
  const result = useQuery({
    enabled: searchable && settled !== null,
    queryKey: ["tasks", "search", settled],
    queryFn: async (): Promise<NamedTaskHit[]> => {
      // The menu is on every page, and reading a name's formatting takes the
      // Markdown parser, so that loads with the first search. A tab left open
      // over a deploy may not find it, and then shows the name as written.
      const [{ results }, text] = await Promise.all([
        tasksFetch<{ results: TaskSearchHit[] }>(
          `/api/tasks/search?${new URLSearchParams({ q: settled ?? "" }).toString()}`
        ),
        import("@/components/tasks/TaskText").catch(() => null),
      ]);
      return results.map((hit) => ({
        ...hit,
        name: text?.plainTaskText(hit.task.content) ?? hit.task.content,
      }));
    },
    placeholderData: keepPreviousData,
    staleTime: 30_000,
  });

  return {
    searchable,
    hits: searchable ? (result.data ?? []) : [],
    searching: searchable && (settled !== normalized || result.isFetching),
    failed: searchable && result.isError,
  };
}

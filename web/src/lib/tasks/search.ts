import type { TaskItem } from "@/lib/tasks/types";

export const TASK_SEARCH_LIMIT = 10;
export const TASK_SEARCH_MIN_LENGTH = 2;
const MAX_QUERY_LENGTH = 100;

/** One open task found by search, with the project it sits in. */
export type TaskSearchHit = {
  task: TaskItem;
  project: { name: string; isInbox: boolean };
};

/**
 * What someone typed into task search: lowercase, single spaces. Returns
 * null when too short to search.
 */
export function normalizeTaskQuery(value: string): string | null {
  const query = value
    .trim()
    .replace(/\s+/g, " ")
    .toLowerCase()
    .slice(0, MAX_QUERY_LENGTH)
    .trim();
  return query.length >= TASK_SEARCH_MIN_LENGTH ? query : null;
}

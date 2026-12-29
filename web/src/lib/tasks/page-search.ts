import type { TaskView } from "@/components/tasks/api";

/**
 * The Productivity page's address: which tab, and on the Tasks tab which
 * view and task. Tasks lived at `/dashboard/tasks` before the page became
 * Productivity; that address now redirects here with the same search, so
 * old links and bookmarks keep working. Free of React and the router so
 * tests can cover it.
 */

export const PRODUCTIVITY_PATH = "/dashboard/productivity";

export const PRODUCTIVITY_TABS = ["tasks", "github"] as const;

export type ProductivityTab = (typeof PRODUCTIVITY_TABS)[number];

export type TasksSearch = {
  view?:
    | "inbox"
    | "today"
    | "upcoming"
    | "project"
    | "label"
    | "filter"
    | "history"
    | "karma";
  projectId?: string;
  label?: string;
  filterId?: string;
  /** A task to open, as Ctrl K search links to it. */
  task?: string;
};

export type ProductivitySearch = TasksSearch & {
  /** Missing means Tasks. */
  tab?: ProductivityTab;
};

const VIEWS = [
  "inbox",
  "today",
  "upcoming",
  "project",
  "label",
  "filter",
  "history",
  "karma",
] as const;
const UUID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

export function validateTasksSearch(
  search: Record<string, unknown>
): TasksSearch {
  return {
    view: VIEWS.find((value) => value === search.view),
    projectId:
      typeof search.projectId === "string" && UUID.test(search.projectId)
        ? search.projectId
        : undefined,
    label:
      typeof search.label === "string" && search.label.length <= 60
        ? search.label
        : undefined,
    filterId:
      typeof search.filterId === "string" && UUID.test(search.filterId)
        ? search.filterId
        : undefined,
    task:
      typeof search.task === "string" && UUID.test(search.task)
        ? search.task
        : undefined,
  };
}

export function parseProductivityTab(value: unknown): ProductivityTab {
  return value === "github" ? "github" : "tasks";
}

export function validateProductivitySearch(
  search: Record<string, unknown>
): ProductivitySearch {
  const tab = parseProductivityTab(search.tab);
  return {
    ...validateTasksSearch(search),
    tab: tab === "tasks" ? undefined : tab,
  };
}

/** Only the fields that are set, so the address stays short. */
export function compactSearch<T extends Record<string, unknown>>(
  search: T
): Partial<T> {
  return Object.fromEntries(
    Object.entries(search).filter(([, value]) => value !== undefined)
  ) as Partial<T>;
}

export function toTaskView(search: TasksSearch): TaskView {
  if (search.view === "project" && search.projectId) {
    return { kind: "project", projectId: search.projectId };
  }
  if (search.view === "label" && search.label) {
    return { kind: "label", label: search.label };
  }
  if (search.view === "filter" && search.filterId) {
    return { kind: "filter", filterId: search.filterId };
  }
  if (
    search.view === "inbox" ||
    search.view === "upcoming" ||
    search.view === "history" ||
    search.view === "karma"
  ) {
    return { kind: search.view };
  }
  return { kind: "today" };
}

export function toTasksSearch(view: TaskView): TasksSearch {
  if (view.kind === "project") {
    return { view: "project", projectId: view.projectId };
  }
  if (view.kind === "label") {
    return { view: "label", label: view.label };
  }
  if (view.kind === "filter") {
    return { view: "filter", filterId: view.filterId };
  }
  return { view: view.kind };
}

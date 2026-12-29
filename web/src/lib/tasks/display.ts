import { priorityLabel, type TaskPriority } from "@/lib/tasks/constants";
import type { TaskItem, TaskLabel, TaskProject } from "@/lib/tasks/types";
import {
  buildTaskTree,
  formatDay,
  localToday,
  type TaskNode,
} from "@/lib/tasks/view";

/**
 * A task view's Display choices, as in Todoist's Display menu: how tasks
 * are grouped and sorted, which ones show, and whether completed tasks
 * show. Pure helpers, safe to import from client code.
 *
 * `null` grouping, sorting and direction are Todoist's defaults (no
 * grouping, its "Smart" order, the sorting's own direction), which here
 * keep the view exactly as it shows without Display choices.
 */

export const TASK_GROUPINGS = [
  "due_date",
  "added_date",
  "deadline",
  "priority",
  "label",
  "project",
] as const;
export type TaskGrouping = (typeof TASK_GROUPINGS)[number];

export const TASK_SORTINGS = [
  "alphabetically",
  "due_date",
  "added_date",
  "deadline",
  "priority",
  "project",
] as const;
export type TaskSorting = (typeof TASK_SORTINGS)[number];

export const TASK_SORT_ORDERS = ["asc", "desc"] as const;
export type TaskSortOrder = (typeof TASK_SORT_ORDERS)[number];

export type TaskDisplay = {
  groupedBy: TaskGrouping | null;
  sortedBy: TaskSorting | null;
  sortOrder: TaskSortOrder | null;
  showCompleted: boolean;
  /** Only tasks with this priority; Kamille-only. */
  priority: TaskPriority | null;
  /** Only tasks with this label; Kamille-only. */
  label: string | null;
};

export const DEFAULT_TASK_DISPLAY: TaskDisplay = {
  groupedBy: null,
  sortedBy: null,
  sortOrder: null,
  showCompleted: false,
  priority: null,
  label: null,
};

export const GROUPING_LABELS: Record<TaskGrouping, string> = {
  due_date: "Date",
  added_date: "Date added",
  deadline: "Deadline",
  priority: "Priority",
  label: "Label",
  project: "Project",
};

export const SORTING_LABELS: Record<TaskSorting, string> = {
  alphabetically: "Name",
  due_date: "Date",
  added_date: "Date added",
  deadline: "Deadline",
  priority: "Priority",
  project: "Project",
};

/**
 * The key a view's choices are stored under: "inbox", "today",
 * "upcoming", "project:<id>", "label:<name>" or "filter:<id>".
 */
export type TaskViewKey = string;

export type DisplayViewKind =
  "inbox" | "today" | "upcoming" | "project" | "label" | "filter";

export function displayViewKey(
  view:
    | { kind: "inbox" | "today" | "upcoming" }
    | { kind: "project"; projectId: string }
    | { kind: "label"; label: string }
    | { kind: "filter"; filterId: string }
): TaskViewKey {
  switch (view.kind) {
    case "project":
      return `project:${view.projectId}`;
    case "label":
      return `label:${view.label}`;
    case "filter":
      return `filter:${view.filterId}`;
    default:
      return view.kind;
  }
}

/** The view a stored key names, or null for a key Kamille doesn't know. */
export function parseDisplayViewKey(
  key: string
):
  | { kind: "inbox" | "today" | "upcoming" }
  | { kind: "project"; id: string }
  | { kind: "label"; name: string }
  | { kind: "filter"; id: string }
  | null {
  if (key === "inbox" || key === "today" || key === "upcoming") {
    return { kind: key };
  }
  const colon = key.indexOf(":");
  if (colon <= 0 || colon === key.length - 1) {
    return null;
  }
  const kind = key.slice(0, colon);
  const rest = key.slice(colon + 1);
  if (kind === "project" || kind === "filter") {
    return { kind, id: rest };
  }
  if (kind === "label") {
    return { kind, name: rest };
  }
  return null;
}

/** What a view's Display menu offers. */
export function displayChoices(kind: DisplayViewKind): {
  groupings: TaskGrouping[];
  sortings: TaskSorting[];
  completed: boolean;
} {
  // Upcoming is always by day, as in Todoist. Projects and the Inbox are
  // one project, so grouping or sorting by project changes nothing.
  const inOneProject = kind === "project" || kind === "inbox";
  return {
    groupings:
      kind === "upcoming"
        ? []
        : TASK_GROUPINGS.filter((g) => !(inOneProject && g === "project")),
    sortings: TASK_SORTINGS.filter((s) => !(inOneProject && s === "project")),
    completed: kind !== "today" && kind !== "upcoming",
  };
}

/** Only the choices a view offers, so a stale stored one doesn't apply. */
export function effectiveDisplay(
  display: TaskDisplay,
  kind: DisplayViewKind
): TaskDisplay {
  const choices = displayChoices(kind);
  return {
    ...display,
    groupedBy:
      display.groupedBy && choices.groupings.includes(display.groupedBy)
        ? display.groupedBy
        : null,
    sortedBy:
      display.sortedBy && choices.sortings.includes(display.sortedBy)
        ? display.sortedBy
        : null,
    showCompleted: choices.completed && display.showCompleted,
  };
}

/** How many choices differ from the defaults, for the menu's button. */
export function changedDisplayCount(display: TaskDisplay): number {
  return [
    display.groupedBy !== null,
    display.sortedBy !== null,
    display.showCompleted,
    display.priority !== null,
    display.label !== null,
  ].filter(Boolean).length;
}

/** The direction a sorting runs in when none is picked, as in Todoist. */
export function defaultSortOrder(sortedBy: TaskSorting): TaskSortOrder {
  return sortedBy === "priority" ? "desc" : "asc";
}

export function filterTasks(
  items: TaskItem[],
  display: Pick<TaskDisplay, "priority" | "label">
): TaskItem[] {
  if (display.priority === null && display.label === null) {
    return items;
  }
  const label = display.label?.toLowerCase();
  return items.filter(
    (task) =>
      (display.priority === null || task.priority === display.priority) &&
      (label === undefined ||
        task.labels.some((name) => name.toLowerCase() === label))
  );
}

/** Live projects in sidebar order, the Inbox first, for project sorting. */
export function projectOrder(projects: TaskProject[]): Map<string, number> {
  const byParent = new Map<string | null, TaskProject[]>();
  for (const project of projects) {
    const list = byParent.get(project.parentProjectId) ?? [];
    list.push(project);
    byParent.set(project.parentProjectId, list);
  }
  for (const list of byParent.values()) {
    list.sort(
      (a, b) =>
        Number(b.isInbox) - Number(a.isInbox) ||
        Number(a.isArchived) - Number(b.isArchived) ||
        a.childOrder - b.childOrder
    );
  }
  const order = new Map<string, number>();
  const place = (project: TaskProject) => {
    if (order.has(project.id)) {
      return;
    }
    order.set(project.id, order.size);
    for (const child of byParent.get(project.id) ?? []) {
      place(child);
    }
  };
  const ids = new Set(projects.map((project) => project.id));
  for (const project of projects) {
    // Roots, and children whose parent isn't in the list.
    if (!(project.parentProjectId && ids.has(project.parentProjectId))) {
      for (const root of byParent.get(project.parentProjectId) ?? []) {
        place(root);
      }
    }
  }
  for (const project of projects) {
    place(project);
  }
  return order;
}

export type DisplayContext = {
  /** Sidebar position of each project, from `projectOrder`. */
  projectOrder: Map<string, number>;
};

/** Sorts after every real value, like a task with no date. */
const MISSING = null;

function dueKey(task: TaskItem): string | null {
  if (!task.due) {
    return MISSING;
  }
  // An all-day task comes before a timed one on the same day, as in
  // Todoist.
  return `${task.due.date} ${task.due.time ? `1${task.due.time}` : "0"}`;
}

function compareNullable<T>(
  a: T | null,
  b: T | null,
  compare: (a: T, b: T) => number
): number {
  if (a === null || b === null) {
    if (a === b) {
      return 0;
    }
    return a === null ? 1 : -1;
  }
  return compare(a, b);
}

const collator = new Intl.Collator("en", {
  sensitivity: "base",
  numeric: true,
});
const compareText = (a: string, b: string) => (a < b ? -1 : a > b ? 1 : 0);
const compareNumber = (a: number, b: number) => a - b;

function comparePrimary(
  sortedBy: TaskSorting,
  a: TaskItem,
  b: TaskItem,
  context: DisplayContext
): number {
  switch (sortedBy) {
    case "alphabetically":
      return collator.compare(a.content, b.content);
    case "due_date":
      return compareNullable(dueKey(a), dueKey(b), compareText);
    case "deadline":
      return compareNullable(
        a.deadline?.date ?? null,
        b.deadline?.date ?? null,
        compareText
      );
    case "added_date":
      return compareText(a.createdAt, b.createdAt);
    case "priority":
      return a.priority - b.priority;
    case "project":
      return compareNullable(
        context.projectOrder.get(a.projectId) ?? null,
        context.projectOrder.get(b.projectId) ?? null,
        compareNumber
      );
    default:
      return 0;
  }
}

/**
 * Sorts each level of a tree by the chosen sorting, keeping subtasks under
 * their parents. Ties keep the order the view had, which is its default
 * order. As in Todoist, a descending sort puts tasks with no value first.
 */
export function sortTaskTree(
  nodes: TaskNode[],
  display: Pick<TaskDisplay, "sortedBy" | "sortOrder">,
  context: DisplayContext
): TaskNode[] {
  const sortedBy = display.sortedBy;
  if (!sortedBy) {
    return nodes;
  }
  const direction =
    (display.sortOrder ?? defaultSortOrder(sortedBy)) === "desc" ? -1 : 1;
  const sortLevel = (level: TaskNode[]): TaskNode[] =>
    level
      .map((node, index) => ({ node, index }))
      .sort(
        (a, b) =>
          comparePrimary(sortedBy, a.node.task, b.node.task, context) *
            direction || a.index - b.index
      )
      .map(({ node }) => ({ ...node, children: sortLevel(node.children) }));
  return sortLevel(nodes);
}

export type TaskGroup = {
  key: string;
  title: string;
  tone?: "destructive";
  nodes: TaskNode[];
};

function priorityTitle(priority: TaskPriority): string {
  return `Priority ${priorityLabel(priority).slice(1)}`;
}

/**
 * Groups a tree's top-level tasks; subtasks stay with their parent.
 * Date groups run from overdue to later with undated tasks last; a task
 * with several labels shows under each of them.
 */
export function groupTaskTree(
  nodes: TaskNode[],
  groupedBy: TaskGrouping,
  options: {
    today: string;
    projects: TaskProject[];
    labels: TaskLabel[];
    context: DisplayContext;
  }
): TaskGroup[] {
  const { today } = options;
  const groups = new Map<string, TaskGroup & { order: string }>();
  const add = (
    key: string,
    order: string,
    title: string,
    node: TaskNode,
    tone?: "destructive"
  ) => {
    let group = groups.get(key);
    if (!group) {
      group = { key, order, title, nodes: [], ...(tone ? { tone } : {}) };
      groups.set(key, group);
    }
    group.nodes.push(node);
  };
  // Sorted by `order`; "~" sorts after digits and letters, for "No date".
  const LAST = "~";
  const pad = (value: number) => String(value).padStart(6, "0");

  const byDay = (
    node: TaskNode,
    day: string | null,
    none: string,
    overdue: boolean
  ) => {
    if (!day) {
      add("none", LAST, none, node);
    } else if (overdue && day < today) {
      add("overdue", "0", "Overdue", node, "destructive");
    } else {
      add(`day:${day}`, `1${day}`, formatDay(day, today), node);
    }
  };

  const labelRank = new Map(
    [...options.labels]
      .sort((a, b) => a.itemOrder - b.itemOrder)
      .map((label, index) => [label.name.toLowerCase(), index])
  );
  const projectNames = new Map(
    options.projects.map((project) => [project.id, project.name])
  );

  for (const node of nodes) {
    const task = node.task;
    switch (groupedBy) {
      case "due_date":
        byDay(node, task.due?.date ?? null, "No date", true);
        break;
      case "deadline":
        byDay(node, task.deadline?.date ?? null, "No deadline", true);
        break;
      case "added_date":
        byDay(
          node,
          task.createdAt ? localToday(new Date(task.createdAt)) : null,
          "No date",
          false
        );
        break;
      case "priority":
        add(
          `priority:${task.priority}`,
          String(5 - task.priority),
          priorityTitle(task.priority),
          node
        );
        break;
      case "project": {
        const rank = options.context.projectOrder.get(task.projectId);
        add(
          `project:${task.projectId}`,
          rank === undefined ? LAST : pad(rank),
          projectNames.get(task.projectId) ?? "Project",
          node
        );
        break;
      }
      case "label": {
        const names = [
          ...new Map(task.labels.map((n) => [n.toLowerCase(), n])).values(),
        ];
        if (names.length === 0) {
          add("label:", LAST, "No label", node);
        }
        for (const name of names) {
          const rank = labelRank.get(name.toLowerCase());
          add(
            `label:${name.toLowerCase()}`,
            rank === undefined ? `1${name.toLowerCase()}` : `0${pad(rank)}`,
            name,
            node
          );
        }
        break;
      }
      default:
        break;
    }
  }
  return [...groups.values()]
    .sort((a, b) => compareText(a.order, b.order))
    .map(({ order: _order, ...group }) => group);
}

/** Every task in a tree, parents before their subtasks. */
export function flattenTaskTree(nodes: TaskNode[]): TaskItem[] {
  return nodes.flatMap((node) => [
    node.task,
    ...flattenTaskTree(node.children),
  ]);
}

/** Builds a tree and sorts it by the view's choices. */
export function displayTree(
  items: TaskItem[],
  display: Pick<TaskDisplay, "sortedBy" | "sortOrder">,
  context: DisplayContext,
  options?: { keepOrder?: boolean }
): TaskNode[] {
  return sortTaskTree(buildTaskTree(items, options), display, context);
}

/** What a task added at the bottom of a group starts with. */
export type GroupAddDefaults = {
  projectId?: string;
  dueDate?: string;
  /** 4 is P1, as Todoist stores it. */
  priority?: TaskPriority;
  label?: string;
};

/**
 * Where a task added inline at the bottom of a group goes, as in Todoist:
 * a project's group adds to that project, a priority's group at that
 * priority, a label's group with that label, and a day's group due that
 * day. Overdue has no add row, so it gives null. Other groups (deadline,
 * added date, "No label") add nothing of their own.
 */
export function groupAddDefaults(
  group: Pick<TaskGroup, "key" | "title">,
  groupedBy: TaskGrouping
): GroupAddDefaults | null {
  const { key } = group;
  if (key === "overdue") {
    return null;
  }
  if (groupedBy === "project" && key.startsWith("project:")) {
    return { projectId: key.slice("project:".length) };
  }
  if (groupedBy === "priority" && key.startsWith("priority:")) {
    const priority = Number(key.slice("priority:".length));
    return priority >= 1 && priority <= 4
      ? { priority: priority as TaskPriority }
      : {};
  }
  if (groupedBy === "label" && key.startsWith("label:") && key !== "label:") {
    return { label: group.title };
  }
  if (groupedBy === "due_date" && key.startsWith("day:")) {
    return { dueDate: key.slice("day:".length) };
  }
  return {};
}

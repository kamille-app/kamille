import type { TaskCompletion, TaskItem, TaskProject } from "@/lib/tasks/types";

/** Pure helpers for showing tasks. Safe to import from client code. */

export type TaskNode = { task: TaskItem; children: TaskNode[] };

function byOrder(a: TaskItem, b: TaskItem): number {
  return a.childOrder - b.childOrder || a.createdAt.localeCompare(b.createdAt);
}

/**
 * Nests subtasks under their parents. A task whose parent isn't in the
 * list (for example a subtask due today whose parent isn't) stays at the top.
 * So does a task in a parent loop (which the server should never store), so
 * the loop is neither hidden nor walked forever.
 */
export function buildTaskTree(
  items: TaskItem[],
  options: { keepOrder?: boolean } = {}
): TaskNode[] {
  const nodes = new Map<string, TaskNode>();
  for (const task of items) {
    nodes.set(task.id, { task, children: [] });
  }
  const roots: TaskNode[] = [];
  const parentOf = (task: TaskItem) =>
    task.parentTaskId ? nodes.get(task.parentTaskId) : undefined;
  const reachesTop = new Set<string>();
  const loops = (task: TaskItem) => {
    const seen = new Set<string>();
    let at: TaskItem | undefined = task;
    while (at && !reachesTop.has(at.id)) {
      if (seen.has(at.id)) {
        return true;
      }
      seen.add(at.id);
      at = parentOf(at)?.task;
    }
    for (const id of seen) {
      reachesTop.add(id);
    }
    return false;
  };
  for (const task of items) {
    const node = nodes.get(task.id) as TaskNode;
    const parent = parentOf(task);
    if (parent && !loops(task)) {
      parent.children.push(node);
    } else {
      // Cut the loop here: this task becomes a top-level row.
      reachesTop.add(task.id);
      roots.push(node);
    }
  }
  const sort = (list: TaskNode[]) => {
    if (!options.keepOrder) {
      list.sort((a, b) => byOrder(a.task, b.task));
    }
    for (const node of list) {
      node.children.sort((a, b) => byOrder(a.task, b.task));
      sort(node.children);
    }
  };
  sort(roots);
  return roots;
}

/**
 * Orders live projects as a tree. A collapsed project stays in the list and
 * hides every nested project under it; a collapsed child stays collapsed
 * when its parent is opened again.
 */
export function projectOutline(projects: TaskProject[]): {
  project: TaskProject;
  depth: number;
  childCount: number;
}[] {
  const byParent = new Map<string | null, TaskProject[]>();
  for (const project of projects) {
    const key = project.parentProjectId;
    byParent.set(key, [...(byParent.get(key) ?? []), project]);
  }
  const out: { project: TaskProject; depth: number; childCount: number }[] = [];
  const placed = new Set<string>();
  const place = (
    project: TaskProject,
    depth: number,
    ancestorCollapsed: boolean
  ) => {
    if (placed.has(project.id)) {
      return;
    }
    placed.add(project.id);
    const children = byParent.get(project.id) ?? [];
    if (!ancestorCollapsed) {
      out.push({ project, depth, childCount: children.length });
    }
    for (const child of children) {
      place(child, depth + 1, ancestorCollapsed || project.isCollapsed);
    }
  };
  for (const project of byParent.get(null) ?? []) {
    place(project, 0, false);
  }
  // A project in a parent loop (which the server should never store) is not
  // under any top-level project. Show it at the top level rather than hide
  // it. One whose parent is simply not in the list stays hidden, as before.
  const byId = new Map(projects.map((project) => [project.id, project]));
  const inLoop = (project: TaskProject) => {
    const seen = new Set<string>();
    let at: TaskProject | undefined = project;
    while (at) {
      if (seen.has(at.id)) {
        return true;
      }
      seen.add(at.id);
      at = at.parentProjectId ? byId.get(at.parentProjectId) : undefined;
    }
    return false;
  };
  for (const project of projects) {
    if (!placed.has(project.id) && inLoop(project)) {
      place(project, 0, false);
    }
  }
  return out;
}

function parseDay(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, date));
}

/** Whole days from `from` to `to`, both YYYY-MM-DD. */
export function daysBetween(from: string, to: string): number {
  return Math.round(
    (parseDay(to).getTime() - parseDay(from).getTime()) / 86_400_000
  );
}

export function formatTime(time: string): string {
  const [hours, minutes] = time.split(":").map(Number);
  const suffix = hours >= 12 ? "PM" : "AM";
  const hour12 = hours % 12 === 0 ? 12 : hours % 12;
  return minutes === 0
    ? `${hour12} ${suffix}`
    : `${hour12}:${String(minutes).padStart(2, "0")} ${suffix}`;
}

/** "Today", "Tomorrow", "Yesterday", a weekday within a week, else "Dec 20". */
export function formatDay(day: string, today: string): string {
  const offset = daysBetween(today, day);
  if (offset === 0) {
    return "Today";
  }
  if (offset === 1) {
    return "Tomorrow";
  }
  if (offset === -1) {
    return "Yesterday";
  }
  const date = parseDay(day);
  if (offset > 1 && offset < 7) {
    return date.toLocaleDateString("en-US", {
      weekday: "long",
      timeZone: "UTC",
    });
  }
  const sameYear = day.slice(0, 4) === today.slice(0, 4);
  return date.toLocaleDateString("en-US", {
    month: "short",
    day: "numeric",
    year: sameYear ? undefined : "numeric",
    timeZone: "UTC",
  });
}

export function formatDue(
  due: { date: string; time: string | null },
  today: string
): string {
  const day = formatDay(due.date, today);
  return due.time ? `${day} ${formatTime(due.time)}` : day;
}

/**
 * How a due date is coloured on a task row, as Todoist does: red once it has
 * passed, green for today, orange for tomorrow, purple for the rest of the
 * coming week and grey after that. A time today that has already gone by
 * counts as overdue, though the task stays in Today. `now` is the local time
 * as HH:MM.
 */
export type DueTone = "overdue" | "today" | "tomorrow" | "week" | "later";

export function dueTone(
  due: { date: string; time: string | null },
  today: string,
  now?: string
): DueTone {
  const offset = daysBetween(today, due.date);
  if (offset < 0) {
    return "overdue";
  }
  if (offset === 0) {
    return due.time && now && due.time.slice(0, 5) < now ? "overdue" : "today";
  }
  if (offset === 1) {
    return "tomorrow";
  }
  return offset < 7 ? "week" : "later";
}

/** Local time as HH:MM, to compare with a due time. */
export function localTime(now = new Date()): string {
  return `${String(now.getHours()).padStart(2, "0")}:${String(now.getMinutes()).padStart(2, "0")}`;
}

export function isOverdue(task: TaskItem, today: string): boolean {
  return !task.checked && task.due !== null && task.due.date < today;
}

/** Groups tasks by due date, in date order. Tasks without a date are left out. */
export function groupByDueDate(
  items: TaskItem[]
): { date: string; tasks: TaskItem[] }[] {
  const groups = new Map<string, TaskItem[]>();
  for (const task of items) {
    if (!task.due) {
      continue;
    }
    const list = groups.get(task.due.date) ?? [];
    list.push(task);
    groups.set(task.due.date, list);
  }
  return [...groups.entries()]
    .sort(([a], [b]) => a.localeCompare(b))
    .map(([date, tasks]) => ({ date, tasks }));
}

export function localToday(now = new Date()): string {
  const month = String(now.getMonth() + 1).padStart(2, "0");
  const day = String(now.getDate()).padStart(2, "0");
  return `${now.getFullYear()}-${month}-${day}`;
}

export function addDays(day: string, amount: number): string {
  const date = parseDay(day);
  date.setUTCDate(date.getUTCDate() + amount);
  return date.toISOString().slice(0, 10);
}

/**
 * Whether a completion still waits for Todoist to set the task's next date.
 * Kamille records it that way when it can't read the repeat rule itself: the
 * next date stays the date that was done until Todoist sends its own.
 */
export function waitsForTodoist(
  completion: Pick<TaskCompletion, "closed" | "due" | "nextDue">
): boolean {
  const { due, nextDue } = completion;
  return (
    !completion.closed &&
    due !== null &&
    nextDue !== null &&
    due.date === nextDue.date &&
    (due.time ?? null) === (nextDue.time ?? null)
  );
}

/**
 * A History day header, as Todoist writes it: "Dec 16 · Today · Wednesday",
 * "Dec 15 · Yesterday · Tuesday", else "Dec 13 · Sunday". The year shows
 * when it isn't this year's.
 */
export function historyDayTitle(day: string, today: string): string {
  const date = parseDay(day);
  const sameYear = day.slice(0, 4) === today.slice(0, 4);
  const parts = [
    date.toLocaleDateString("en-US", {
      month: "short",
      day: "numeric",
      year: sameYear ? undefined : "numeric",
      timeZone: "UTC",
    }),
  ];
  const offset = daysBetween(today, day);
  if (offset === 0) {
    parts.push("Today");
  } else if (offset === -1) {
    parts.push("Yesterday");
  }
  parts.push(
    date.toLocaleDateString("en-US", { weekday: "long", timeZone: "UTC" })
  );
  return parts.join(" · ");
}

export const HISTORY_RANGES = [
  "any",
  "today",
  "yesterday",
  "week",
  "month",
] as const;
export type HistoryRange = (typeof HISTORY_RANGES)[number];

export const HISTORY_RANGE_LABELS: Record<HistoryRange, string> = {
  any: "Any date",
  today: "Today",
  yesterday: "Yesterday",
  week: "Last 7 days",
  month: "Last 30 days",
};

/** Local midnight of a YYYY-MM-DD day. */
function localMidnight(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(year ?? 0, (month ?? 1) - 1, date ?? 1);
}

/** The window a History range covers, from local midnights. */
export function historyWindow(
  range: HistoryRange,
  today: string
): { since?: string; until?: string } {
  const start = (offset: number) =>
    localMidnight(addDays(today, offset)).toISOString();
  switch (range) {
    case "today":
      return { since: start(0) };
    case "yesterday":
      return { since: start(-1), until: start(0) };
    case "week":
      return { since: start(-6) };
    case "month":
      return { since: start(-29) };
    default:
      return {};
  }
}

/** Groups History entries by the local day they happened. */
export function groupHistoryByDay<T extends { at: string }>(
  entries: T[]
): { day: string; entries: T[] }[] {
  const groups: { day: string; entries: T[] }[] = [];
  for (const entry of entries) {
    const day = localToday(new Date(entry.at));
    const last = groups.at(-1);
    if (last?.day === day) {
      last.entries.push(entry);
    } else {
      groups.push({ day, entries: [entry] });
    }
  }
  return groups;
}

export function csvCell(value: string): string {
  // A leading =, +, - or @ would run as a formula in a spreadsheet.
  const safe = /^[=+\-@]/.test(value) ? `'${value}` : value;
  return /[",\n\r]/.test(safe) ? `"${safe.replace(/"/g, '""')}"` : safe;
}

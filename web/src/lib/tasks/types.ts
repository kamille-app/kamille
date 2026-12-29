import type { TodoistProductivityStats } from "@/integrations/todoist/productivity";
import type {
  TaskColor,
  TaskDurationUnit,
  TaskPriority,
  TaskViewStyle,
} from "@/lib/tasks/constants";
import type {
  HistoryChange,
  HistoryEvent,
  HistoryFilter,
} from "@/lib/tasks/history-events";

/** API shapes for Kamille tasks. Safe to import from client code. */

export type TaskProject = {
  id: string;
  parentProjectId: string | null;
  name: string;
  description: string;
  color: TaskColor;
  viewStyle: TaskViewStyle;
  childOrder: number;
  defaultOrder: number;
  isInbox: boolean;
  isFavorite: boolean;
  isCollapsed: boolean;
  isArchived: boolean;
  openTaskCount: number;
  createdAt: string;
  updatedAt: string;
  version: number;
};

export type TaskSection = {
  id: string;
  projectId: string;
  name: string;
  description: string;
  sectionOrder: number;
  isCollapsed: boolean;
  isArchived: boolean;
  createdAt: string;
  updatedAt: string;
  version: number;
};

export type TaskLabel = {
  id: string;
  name: string;
  color: TaskColor;
  itemOrder: number;
  isFavorite: boolean;
  version: number;
};

/** A saved filter: a Todoist filter query under a name. */
export type TaskFilter = {
  id: string;
  name: string;
  query: string;
  color: TaskColor;
  itemOrder: number;
  isFavorite: boolean;
  version: number;
};

/** One comma-separated list of a filter, with the open tasks it matches. */
export type TaskFilterGroup = { title: string; tasks: TaskItem[] };

export type TaskDue = {
  date: string;
  /** HH:MM, or null for an all-day task. */
  time: string | null;
  /** IANA zone, or null when the time floats with the user. */
  timezone: string | null;
  string: string;
  isRecurring: boolean;
  lang: string;
};

export type TaskItem = {
  id: string;
  projectId: string;
  sectionId: string | null;
  parentTaskId: string | null;
  content: string;
  description: string;
  priority: TaskPriority;
  labels: string[];
  due: TaskDue | null;
  deadline: { date: string; lang: string } | null;
  duration: { amount: number; unit: TaskDurationUnit } | null;
  childOrder: number;
  dayOrder: number;
  isCollapsed: boolean;
  isUncompletable: boolean;
  checked: boolean;
  completedAt: string | null;
  createdAt: string;
  updatedAt: string;
  version: number;
  /**
   * Direct subtasks that aren't deleted, and how many of them are done, as
   * Todoist's "0/5". Counted on the server, so it holds whether or not the
   * subtasks are in the same list.
   */
  subtasks: TaskSubtaskCounts;
  /** Todoist comments on the task, for the count on its row. */
  commentCount: number;
};

export type TaskSubtaskCounts = { total: number; done: number };

/** A Todoist comment on a task. */
export type TaskComment = {
  id: string;
  content: string;
  postedAt: string;
  /** Written by this account, so it can be edited and deleted here. */
  mine: boolean;
  attachment: {
    /** "file", "image", "url" and so on, as Todoist names them. */
    resourceType: string;
    /** The file's or the link's name. */
    name: string;
    url: string;
  } | null;
};

/**
 * A task's comments. `todoist` says why there may be none: comments live in
 * Todoist, so a task needs Todoist connected and the task in Todoist.
 */
export type TaskCommentList = {
  todoist: "ready" | "not_connected" | "not_synced" | "reconnect";
  comments: TaskComment[];
  /** Said above the list when it may be out of date. */
  notice: string | null;
};

/**
 * One thing done, on the History page: a task added, completed, moved and so
 * on. Read from Todoist's activity log when Todoist is connected, else from
 * Kamille's own records.
 */
export type TaskHistoryEntry = {
  /** Stable key for the list. */
  id: string;
  event: HistoryEvent;
  /** When it happened. */
  at: string;
  /** The task, project or section's name, or a comment's text. */
  content: string;
  /** The Kamille task, when it is linked and still exists. */
  taskId: string | null;
  /** The task a comment is on. */
  parentContent: string | null;
  /** What an update changed, when known. */
  change: HistoryChange | null;
  project: { id: string | null; name: string; color: TaskColor } | null;
  /** The app it came through, when it wasn't the one read. */
  via: "Kamille" | "Todoist" | null;
};

export type TaskHistoryPage = {
  entries: TaskHistoryEntry[];
  nextCursor: string | null;
  /** Where the list came from. */
  source: "todoist" | "kamille";
  /** Days of history Todoist's plan keeps; null when unlimited or unknown. */
  historyDays: number | null;
  /** Why the list isn't Todoist's own, when it should have been. */
  notice: string | null;
  /**
   * The filters the list could answer. Kamille's own records have no edits,
   * moves or comments, so the page can say so.
   */
  supports: HistoryFilter[] | "all";
};

/** One entry in a task's completion history. */
export type TaskCompletion = {
  id: string;
  taskId: string;
  projectId: string;
  content: string;
  completedAt: string;
  /** The occurrence that was done. */
  due: { date: string; time: string | null; string: string | null } | null;
  /** Where a repeating task moved, or null when the task closed. */
  nextDue: { date: string; time: string | null } | null;
  closed: boolean;
  source: "app" | "auto" | "todoist";
  /** True for the latest completion of a task, which can be undone. */
  canUndo: boolean;
};

/** A Todoist project named in the Karma view's completed counts. */
export type KarmaProject = {
  remoteProjectId: string;
  /** Kamille's own project, when the two are linked. */
  projectId: string | null;
  name: string | null;
  color: TaskColor | null;
};

/** The Karma view: Todoist's productivity stats and Kamille's karma history. */
export type TaskKarmaPage =
  | { connected: false }
  | {
      connected: true;
      /** Null when Todoist couldn't be read and Kamille has nothing saved. */
      stats: TodoistProductivityStats | null;
      /** When `stats` was read from Todoist, ISO. */
      fetchedAt: string | null;
      /** Karma by day, oldest first, from every read Kamille kept. */
      history: { date: string; karma: number }[];
      projects: KarmaProject[];
      /** Why the stats may be out of date, when they are. */
      notice: string | null;
    };

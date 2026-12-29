import { csvCell, formatDay, formatTime, localToday } from "@/lib/tasks/view";

/**
 * What the History page can show and filter by. Pure, so client code can
 * import it.
 *
 * Todoist's activity log is the source when it's connected. Its raw API
 * still uses the old names, "item" for a task and "note" for a comment.
 */

export const HISTORY_OBJECTS = [
  "task",
  "comment",
  "project",
  "section",
] as const;
export type HistoryObject = (typeof HISTORY_OBJECTS)[number];

export const HISTORY_ACTIONS = [
  "added",
  "updated",
  "completed",
  "uncompleted",
  "deleted",
  "moved",
  "archived",
  "unarchived",
  "shared",
  "left",
] as const;
export type HistoryAction = (typeof HISTORY_ACTIONS)[number];

export type HistoryEvent = `${HistoryObject}:${HistoryAction}`;

/** What an update changed, when Todoist says. */
export type HistoryChange =
  | { kind: "renamed"; from: string }
  | { kind: "due"; to: string | null }
  | { kind: "description"; to: string; added: boolean }
  | { kind: "descriptionRemoved" };

/** The filter's choices, grouped like Todoist's "Filter by action". */
export const HISTORY_FILTER_GROUPS = [
  {
    label: "Tasks",
    options: [
      { value: "task:added", label: "Added tasks" },
      { value: "task:updated", label: "Updated tasks" },
      { value: "task:completed", label: "Completed tasks" },
      { value: "task:uncompleted", label: "Uncompleted tasks" },
      { value: "task:deleted", label: "Deleted tasks" },
      { value: "task:moved", label: "Moved tasks" },
    ],
  },
  {
    label: "Comments",
    options: [
      { value: "comment:added", label: "Added comments" },
      { value: "comment:deleted", label: "Deleted comments" },
    ],
  },
  {
    label: "Projects",
    options: [
      { value: "project:added", label: "Added projects" },
      { value: "project:renamed", label: "Renamed projects" },
      { value: "project:archived", label: "Archived projects" },
      { value: "project:unarchived", label: "Unarchived projects" },
      { value: "project:joined", label: "Joined projects" },
      { value: "project:left", label: "Left projects" },
    ],
  },
] as const;

export type HistoryFilter =
  (typeof HISTORY_FILTER_GROUPS)[number]["options"][number]["value"];

export const HISTORY_FILTERS: readonly HistoryFilter[] =
  HISTORY_FILTER_GROUPS.flatMap((group) =>
    group.options.map((option) => option.value)
  );

const FILTER_LABELS = new Map<string, string>(
  HISTORY_FILTER_GROUPS.flatMap((group) =>
    group.options.map((option) => [option.value, option.label] as const)
  )
);

export function historyFilterLabel(filter: HistoryFilter): string {
  return FILTER_LABELS.get(filter) ?? filter;
}

/** Turns `events=a,b` into known filters; anything else is dropped. */
export function parseHistoryFilters(
  value: string | undefined
): HistoryFilter[] {
  if (!value) {
    return [];
  }
  const known = new Set<string>(HISTORY_FILTERS);
  return [
    ...new Set(
      value
        .split(",")
        .map((part) => part.trim())
        .filter((part): part is HistoryFilter => known.has(part))
    ),
  ];
}

/** The filter an event falls under, if any. */
export function filterForEvent(event: HistoryEvent): HistoryFilter | null {
  switch (event) {
    case "project:updated":
      return "project:renamed";
    case "project:shared":
      return "project:joined";
    default:
      return (FILTER_LABELS.has(event) ? event : null) as HistoryFilter | null;
  }
}

/** Todoist's `object_event_types` for a filter. */
export function todoistEventType(filter: HistoryFilter): string {
  const [object, action] = filter.split(":") as [string, string];
  const todoistObject =
    object === "task" ? "item" : object === "comment" ? "note" : object;
  const todoistAction =
    action === "renamed" ? "updated" : action === "joined" ? "shared" : action;
  return `${todoistObject}:${todoistAction}`;
}

/**
 * What Kamille keeps by itself. Edits, moves and comments only exist in
 * Todoist's log.
 */
export const LOCAL_HISTORY_FILTERS: readonly HistoryFilter[] = [
  "task:added",
  "task:completed",
  "task:uncompleted",
  "task:deleted",
  "project:added",
  "project:archived",
];

export type HistoryEntryLike = {
  event: HistoryEvent;
  content: string;
  parentContent: string | null;
  change: HistoryChange | null;
  project: { name: string } | null;
};

/**
 * One History row in words, like Todoist's "You completed …".
 * `subject` is the task, comment's task, project or section the row is about;
 * `note` is a comment's text, shown under the row.
 */
export type HistorySentence = {
  lead: string;
  subject: string;
  tail: string | null;
  note: string | null;
};

/**
 * Formats a due date from the activity log. Todoist sends a date, a floating
 * date and time, or a UTC time; the last is shown in the browser's zone.
 */
export function formatActivityDue(value: string, today: string): string {
  const dateOnly = /^\d{4}-\d{2}-\d{2}$/.exec(value);
  if (dateOnly) {
    return formatDay(value, today);
  }
  const floating = /^(\d{4}-\d{2}-\d{2})T(\d{2}:\d{2})(:\d{2}(\.\d+)?)?$/.exec(
    value
  );
  if (floating?.[1] && floating[2]) {
    return `${formatDay(floating[1], today)} ${formatTime(floating[2])}`;
  }
  const at = new Date(value);
  if (Number.isNaN(at.getTime())) {
    return value;
  }
  const clock = `${String(at.getHours()).padStart(2, "0")}:${String(at.getMinutes()).padStart(2, "0")}`;
  return `${formatDay(localToday(at), today)} ${formatTime(clock)}`;
}

function taskSentence(
  entry: HistoryEntryLike,
  action: HistoryAction,
  today: string
): HistorySentence {
  const subject = entry.content;
  const plain = (lead: string, tail: string | null = null) => ({
    lead,
    subject,
    tail,
    note: null,
  });
  switch (action) {
    case "added":
      return plain("You added");
    case "completed":
      return plain("You completed");
    case "uncompleted":
      return plain("You uncompleted");
    case "deleted":
      return plain("You deleted");
    case "moved":
      return plain(
        "You moved",
        entry.project ? `to ${entry.project.name}` : null
      );
    case "updated": {
      const change = entry.change;
      if (change?.kind === "renamed") {
        return {
          lead: "You renamed",
          subject: change.from,
          tail: `to ${subject}`,
          note: null,
        };
      }
      if (change?.kind === "due") {
        return change.to
          ? plain(
              "You changed the date of",
              `to ${formatActivityDue(change.to, today)}`
            )
          : plain("You removed the date of");
      }
      if (change?.kind === "description") {
        return change.added
          ? {
              lead: "You added a description to",
              subject,
              tail: null,
              note: change.to,
            }
          : {
              lead: "You changed the description of",
              subject,
              tail: null,
              note: change.to,
            };
      }
      if (change?.kind === "descriptionRemoved") {
        return plain("You removed the description of");
      }
      return plain("You updated");
    }
    default:
      return plain(`You ${action}`);
  }
}

export function describeHistoryEntry(
  entry: HistoryEntryLike,
  today: string
): HistorySentence {
  const [object, action] = entry.event.split(":") as [
    HistoryObject,
    HistoryAction,
  ];
  if (object === "task") {
    return taskSentence(entry, action, today);
  }
  if (object === "comment") {
    const subject = entry.parentContent ?? "a task";
    return {
      lead:
        action === "deleted" ? "You deleted a comment on" : "You commented on",
      subject,
      tail: null,
      note: action === "deleted" ? null : entry.content,
    };
  }
  const noun = object === "project" ? "project" : "section";
  if (action === "updated" && entry.change?.kind === "renamed") {
    return {
      lead: `You renamed ${noun}`,
      subject: entry.change.from,
      tail: `to ${entry.content}`,
      note: null,
    };
  }
  const verb = action === "shared" ? "joined" : action;
  return {
    lead: `You ${verb} ${noun}`,
    subject: entry.content,
    tail: null,
    note: null,
  };
}

/** The sentence as plain text, for the CSV export. */
export function historySentenceText(sentence: HistorySentence): string {
  return [sentence.lead, sentence.subject, sentence.tail]
    .filter((part) => part)
    .join(" ");
}

/** History entries as CSV, one row per event. */
export function historyCsv(
  entries: (HistoryEntryLike & { at: string; via: string | null })[],
  today: string
): string {
  const rows = [
    ["Date", "Action", "What", "Project", "Via"],
    ...entries.map((entry) => {
      const sentence = describeHistoryEntry(entry, today);
      return [
        entry.at,
        historySentenceText(sentence),
        sentence.note ?? "",
        entry.project?.name ?? "",
        entry.via ?? "",
      ];
    }),
  ];
  return `${rows.map((row) => row.map(csvCell).join(",")).join("\r\n")}\r\n`;
}

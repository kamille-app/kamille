import { firstOccurrence, parseRepeat } from "@/lib/tasks/recurrence";
import type { TaskCompletion, TaskItem } from "@/lib/tasks/types";
import { formatDue, waitsForTodoist } from "@/lib/tasks/view";

/** A task's date, time and repeat rule as the Date picker edits them. */
export type DueDraft = {
  date: string | null;
  /** HH:MM, or null for all day. */
  time: string | null;
  /** A repeat rule such as "every monday", or "" for none. */
  repeat: string;
};

export function dueDraftFrom(task: TaskItem): DueDraft {
  return {
    date: task.due?.date ?? null,
    time: task.due?.time ?? null,
    repeat: task.due?.isRecurring ? task.due.string : "",
  };
}

/**
 * A repeat rule the task came with (from Todoist) that Kamille can't read.
 * Todoist keeps working it out, so it can stay as long as it isn't retyped.
 */
export function keptRule(task: TaskItem, draft: DueDraft): boolean {
  const text = draft.repeat.trim();
  if (!(text && task.due?.isRecurring && text === task.due.string.trim())) {
    return false;
  }
  // Todoist's own wording ("daily", or a language Kamille doesn't read).
  const parsed = parseRepeat(text);
  return !(parsed.recurring && parsed.rule);
}

/** Whether the draft's date and time are still the task's own. */
export function sameDate(task: TaskItem, draft: DueDraft): boolean {
  return (
    draft.date === (task.due?.date ?? null) &&
    draft.time === (task.due?.time ?? null)
  );
}

/** What the Repeat field says under it: the first date, or why it can't. */
export function repeatHint(
  task: TaskItem,
  draft: DueDraft,
  today: string
): { ok: boolean; text: string } | null {
  const text = draft.repeat.trim();
  if (!text) {
    return null;
  }
  if (keptRule(task, draft)) {
    return sameDate(task, draft)
      ? { ok: true, text: "Todoist works out this repeat's dates" }
      : {
          ok: false,
          text: "To change the date, type a repeat Kamille can read",
        };
  }
  const parsed = parseRepeat(text);
  if (!parsed.recurring) {
    return {
      ok: false,
      text: 'Start a repeat with "every", like "every monday"',
    };
  }
  if (!parsed.rule) {
    return { ok: false, text: parsed.error };
  }
  if (draft.date) {
    return { ok: true, text: "Repeats from the due date" };
  }
  const first = firstOccurrence(parsed.rule, today);
  return { ok: true, text: `Starts ${formatDue(first, today)}` };
}

function dueBody(task: TaskItem, draft: DueDraft) {
  const repeat = draft.repeat.trim();
  const timezone = draft.time ? (task.due?.timezone ?? null) : null;
  if (repeat) {
    return {
      ...(draft.date ? { date: draft.date } : {}),
      // Leave the time out so a time in the rule ("at 9am") applies.
      ...(draft.time || draft.date ? { time: draft.time } : {}),
      timezone,
      string: repeat,
    };
  }
  return draft.date ? { date: draft.date, time: draft.time, timezone } : null;
}

/**
 * What a Date pick sends: nothing when it didn't change (or keeps a rule
 * Todoist works out), an error when the repeat can't be read (it is never
 * sent), else the new due date.
 */
export function duePatch(
  task: TaskItem,
  draft: DueDraft,
  today: string
):
  | { kind: "none" }
  | { kind: "error"; message: string }
  | { kind: "save"; patch: Record<string, unknown> } {
  const before = dueDraftFrom(task);
  const repeat = draft.repeat.trim();
  if (
    before.date === draft.date &&
    before.time === draft.time &&
    before.repeat.trim() === repeat
  ) {
    return { kind: "none" };
  }
  const hint = repeatHint(task, draft, today);
  if (hint && !hint.ok) {
    return { kind: "error", message: hint.text };
  }
  if (keptRule(task, draft) && sameDate(task, draft)) {
    return { kind: "none" };
  }
  return { kind: "save", patch: { due: dueBody(task, draft), today } };
}

/**
 * How a Date pick shows on the task until the server answers: the server
 * works out the rest (a repeat's next date, Todoist's wording).
 */
export function dueShown(
  task: TaskItem,
  draft: DueDraft,
  today: string
): TaskItem["due"] {
  const repeat = draft.repeat.trim();
  let date = draft.date;
  if (!date && repeat) {
    const parsed = parseRepeat(repeat);
    date =
      parsed.recurring && parsed.rule
        ? firstOccurrence(parsed.rule, today).date
        : (task.due?.date ?? null);
  }
  if (!date) {
    return null;
  }
  return {
    date,
    time: draft.time,
    timezone: draft.time ? (task.due?.timezone ?? null) : null,
    string: repeat || date,
    isRecurring: repeat !== "",
    lang: task.due?.lang ?? "en",
  };
}

export function completionLine(
  completion: TaskCompletion,
  today: string
): string {
  const when = new Date(completion.completedAt).toLocaleString(undefined, {
    month: "short",
    day: "numeric",
    hour: "numeric",
    minute: "2-digit",
  });
  if (waitsForTodoist(completion)) {
    return `${when} · waiting for Todoist's next date`;
  }
  if (completion.nextDue) {
    return `${when} · moved to ${formatDue(completion.nextDue, today)}`;
  }
  return `${when} · completed`;
}

export function formatDuration(duration: TaskItem["duration"]): string | null {
  if (!duration) {
    return null;
  }
  if (duration.unit === "day") {
    return `${duration.amount} ${duration.amount === 1 ? "day" : "days"}`;
  }
  const hours = Math.floor(duration.amount / 60);
  const minutes = duration.amount % 60;
  if (hours === 0) {
    return `${minutes} min`;
  }
  return minutes === 0 ? `${hours} h` : `${hours} h ${minutes} min`;
}

/**
 * Reads Todoist-style quick add text such as
 * "Pay rent tomorrow 9am #Chores @bills p2 every month" into a task name
 * and the parts it asks for: a due date and time, a repeat rule, a project,
 * labels and a priority.
 *
 * Pure and safe to import from client code. The caller passes the user's own
 * "today" as YYYY-MM-DD. Like Todoist, only one date and one repeat count:
 * a later one wins over an earlier one.
 */

import { formatClock, parseClock } from "@/components/date-time/clock";
import { parseTypedDate } from "@/lib/dates/typed-date";
import {
  firstOccurrence,
  looksRecurring,
  parseRepeat,
  type RepeatRule,
} from "@/lib/tasks/recurrence";

export type QuickAddTokenKind =
  "date" | "repeat" | "priority" | "project" | "label";

export type QuickAddToken = {
  kind: QuickAddTokenKind;
  /** Character range in the typed text, end exclusive. */
  start: number;
  end: number;
  text: string;
};

export type QuickAddProject = { id: string; name: string };
export type QuickAddLabel = { name: string };

export type QuickAddDue = {
  date: string;
  time: string | null;
  /** The repeat rule as Todoist reads it, or null for a one-off date. */
  string: string | null;
};

export type QuickAddResult = {
  /** The task name with the recognised parts taken out. */
  content: string;
  /** Every recognised part, in text order. Only the last date and repeat count. */
  tokens: QuickAddToken[];
  due: QuickAddDue | null;
  /** Todoist's API value: 4 is P1, 1 is P4. */
  priority: 1 | 2 | 3 | 4 | null;
  projectId: string | null;
  labels: string[];
};

export type QuickAddOptions = {
  today: string;
  projects?: QuickAddProject[];
  labels?: QuickAddLabel[];
  /** Keys from tokenKey() the user turned back into plain text. */
  dismissed?: ReadonlySet<string>;
};

/** A stable key for a recognised part, used to turn it back into text. */
export function tokenKey(token: Pick<QuickAddToken, "kind" | "text">): string {
  return `${token.kind}:${token.text.toLowerCase()}`;
}

type Word = { start: number; end: number; text: string; lower: string };

/** Longest date, time or repeat phrase looked at, in words. */
const MAX_PHRASE_WORDS = 8;

/**
 * Words that read as dates on their own but are too often just words in a
 * task name ("Walk in the sun", "tom's party").
 */
const AMBIGUOUS_ALONE = new Set([
  "tod",
  "tom",
  "sun",
  "sat",
  "wed",
  "mar",
  "may",
  "weekend",
]);

const RELATIVE_WITHOUT_IN = /^\d+\s?(d|days?|w|wks?|weeks?|mos?|months?)$/;

function splitWords(text: string): Word[] {
  const words: Word[] = [];
  for (const match of text.matchAll(/\S+/g)) {
    let value = match[0];
    // A comma or full stop after a word isn't part of it ("tomorrow, 9am").
    const trimmed = value.replace(/[,;.]+$/, "");
    if (trimmed.length > 0) {
      value = trimmed;
    }
    const start = match.index ?? 0;
    words.push({
      start,
      end: start + value.length,
      text: value,
      lower: value.toLowerCase(),
    });
  }
  return words;
}

function readDate(phrase: string, today: string): string | null {
  const text = phrase.replace(/^(on|by|due)\s+/, "");
  if (AMBIGUOUS_ALONE.has(text)) {
    return null;
  }
  // A number in a name ("Pack for 3 days", "Buy 2") isn't a date; "in 3
  // days", "12/20" and "20 dec" are.
  if (/^\d+$/.test(text) || RELATIVE_WITHOUT_IN.test(text)) {
    return null;
  }
  return parseTypedDate(text, today);
}

function readTime(phrase: string): string | null {
  const at = /^at\s+/.test(phrase);
  const text = phrase.replace(/^at\s+/, "");
  // A bare number is only a time after "at" ("at 9"), never in a name.
  const clockLike =
    /^(noon|midday|midnight)$/.test(text) ||
    /\d\s?(am|pm|a\.m\.|p\.m\.)$/.test(text) ||
    /^\d{1,2}:\d{2}$/.test(text) ||
    (at && /^\d{1,2}$/.test(text));
  return clockLike ? parseClock(text) : null;
}

/** A date and time phrase: "tomorrow", "fri at 5pm", "9am tomorrow", "5pm". */
function readWhen(
  phrase: string,
  today: string
): { date: string | null; time: string | null } | null {
  const date = readDate(phrase, today);
  if (date) {
    return { date, time: null };
  }
  const time = readTime(phrase);
  if (time) {
    return { date: null, time };
  }
  const parts = phrase.split(" ");
  for (let split = 1; split < parts.length; split += 1) {
    const left = parts.slice(0, split).join(" ");
    const right = parts.slice(split).join(" ");
    const leftDate = readDate(left, today);
    const rightTime = leftDate ? readTime(right) : null;
    if (leftDate && rightTime) {
      return { date: leftDate, time: rightTime };
    }
    const leftTime = readTime(left);
    const rightDate = leftTime ? readDate(right, today) : null;
    if (leftTime && rightDate) {
      return { date: rightDate, time: leftTime };
    }
  }
  return null;
}

/** Only phrases that start with "every" or "after" repeat, so "Weekly review" stays a name. */
function readRepeat(phrase: string): RepeatRule | null {
  if (!/^(every!?|ev!?|everyday|after)(\s|$)|^every!\S/.test(phrase)) {
    return null;
  }
  if (!looksRecurring(phrase)) {
    return null;
  }
  const parsed = parseRepeat(phrase);
  return parsed.recurring && parsed.rule ? parsed.rule : null;
}

const MONTH_ABBREVIATIONS = [
  "jan",
  "feb",
  "mar",
  "apr",
  "may",
  "jun",
  "jul",
  "aug",
  "sep",
  "oct",
  "nov",
  "dec",
];

/**
 * "dec 18" or "jan 4 2028", in words both Kamille and Todoist read. A fixed
 * day rather than "tomorrow", because Todoist reads the words when the task
 * syncs, which may be after midnight.
 */
function startWords(date: string, today: string): string {
  const [year, month, day] = date.split("-").map(Number);
  const words = `${MONTH_ABBREVIATIONS[month - 1]} ${day}`;
  // Without a year, a month and day means the next one from today.
  const thisYear = Number(today.slice(0, 4));
  const assumedYear =
    `${thisYear}-${date.slice(5)}` >= today ? thisYear : thisYear + 1;
  return year === assumedYear ? words : `${words} ${year}`;
}

/** "9am", "5:30pm", for a repeat string. */
function timeWords(time: string): string {
  return formatClock(time).replace(" ", "").toLowerCase();
}

function resolveDue(
  dateToken: { date: string | null; time: string | null } | null,
  repeat: { rule: RepeatRule; text: string } | null,
  today: string
): QuickAddDue | null {
  if (!repeat) {
    if (!dateToken) {
      return null;
    }
    return {
      date: dateToken.date ?? today,
      time: dateToken.time,
      string: null,
    };
  }
  let text = repeat.text.toLowerCase().replace(/\s+/g, " ").trim();
  if (dateToken) {
    if (dateToken.time && !repeat.rule.time) {
      text += ` at ${timeWords(dateToken.time)}`;
    }
    if (dateToken.date && dateToken.date !== today && !repeat.rule.start) {
      text += ` starting ${startWords(dateToken.date, today)}`;
    }
  }
  const parsed = parseRepeat(text);
  const rule = parsed.recurring && parsed.rule ? parsed.rule : repeat.rule;
  const first = firstOccurrence(rule, today);
  return {
    date: first.date,
    time: first.time ?? dateToken?.time ?? null,
    string: text,
  };
}

/** Reads quick add text. See the module comment. */
export function parseQuickAdd(
  input: string,
  options: QuickAddOptions
): QuickAddResult {
  const { today, projects = [], labels = [], dismissed } = options;
  const isDismissed = (kind: QuickAddTokenKind, text: string) =>
    dismissed?.has(tokenKey({ kind, text })) ?? false;
  const words = splitWords(input);
  const used = new Array<boolean>(words.length).fill(false);
  const tokens: QuickAddToken[] = [];

  let projectId: string | null = null;
  let priority: QuickAddResult["priority"] = null;
  const labelNames: string[] = [];

  // Projects: "#" and the longest project name that follows, spaces and all.
  const byLength = [...projects].sort((a, b) => b.name.length - a.name.length);
  for (let index = 0; index < words.length; index += 1) {
    const word = words[index];
    if (!word.text.startsWith("#") || word.text.length < 2) {
      continue;
    }
    const after = input.slice(word.start + 1).toLowerCase();
    const project = byLength.find((candidate) => {
      const name = candidate.name.toLowerCase();
      if (!after.startsWith(name)) {
        return false;
      }
      const next = after.charAt(name.length);
      return next === "" || /[\s,;.]/.test(next);
    });
    if (!project) {
      continue;
    }
    const end = word.start + 1 + project.name.length;
    const text = input.slice(word.start, end);
    if (isDismissed("project", text)) {
      continue;
    }
    for (let other = index; other < words.length; other += 1) {
      if (words[other].start < end) {
        used[other] = true;
      }
    }
    tokens.push({ kind: "project", start: word.start, end, text });
    projectId = project.id;
  }

  // Labels and priority: one word each.
  for (let index = 0; index < words.length; index += 1) {
    const word = words[index];
    if (used[index]) {
      continue;
    }
    const label = /^@([^\s@]{1,60})$/.exec(word.text);
    if (label && !isDismissed("label", word.text)) {
      const known = labels.find(
        (candidate) => candidate.name.toLowerCase() === label[1].toLowerCase()
      );
      const name = known?.name ?? label[1];
      if (
        !labelNames.some((value) => value.toLowerCase() === name.toLowerCase())
      ) {
        labelNames.push(name);
      }
      used[index] = true;
      tokens.push({
        kind: "label",
        start: word.start,
        end: word.end,
        text: word.text,
      });
      continue;
    }
    const level = /^p([1-4])$/i.exec(word.text);
    if (level && !isDismissed("priority", word.text)) {
      priority = (5 - Number(level[1])) as 1 | 2 | 3 | 4;
      used[index] = true;
      tokens.push({
        kind: "priority",
        start: word.start,
        end: word.end,
        text: word.text,
      });
    }
  }

  // Dates, times and repeats: the longest phrase at each word wins.
  let when: { date: string | null; time: string | null } | null = null;
  let repeat: { rule: RepeatRule; text: string } | null = null;
  const timeline: QuickAddToken[] = [];
  let index = 0;
  while (index < words.length) {
    if (used[index]) {
      index += 1;
      continue;
    }
    let matched = 0;
    let limit = 0;
    while (
      limit < MAX_PHRASE_WORDS &&
      index + limit < words.length &&
      !used[index + limit]
    ) {
      limit += 1;
    }
    for (let length = limit; length >= 1; length -= 1) {
      const last = words[index + length - 1];
      const start = words[index].start;
      const text = input.slice(start, last.end);
      const phrase = words
        .slice(index, index + length)
        .map((word) => word.lower)
        .join(" ");
      const rule = readRepeat(phrase);
      if (rule) {
        if (isDismissed("repeat", text)) {
          matched = length;
          break;
        }
        repeat = { rule, text };
        timeline.push({ kind: "repeat", start, end: last.end, text });
        matched = length;
        break;
      }
      const found = readWhen(phrase, today);
      if (found) {
        if (isDismissed("date", text)) {
          matched = length;
          break;
        }
        when = found;
        timeline.push({ kind: "date", start, end: last.end, text });
        matched = length;
        break;
      }
    }
    if (matched > 0) {
      for (let offset = 0; offset < matched; offset += 1) {
        used[index + offset] = true;
      }
      index += matched;
    } else {
      index += 1;
    }
  }

  // Only the last date and the last repeat count, like Todoist.
  const lastDate = timeline.filter((token) => token.kind === "date").at(-1);
  const lastRepeat = timeline.filter((token) => token.kind === "repeat").at(-1);
  for (const token of [lastDate, lastRepeat]) {
    if (token) {
      tokens.push(token);
    }
  }
  tokens.sort((a, b) => a.start - b.start);

  let content = "";
  let cursor = 0;
  for (const token of tokens) {
    content += `${input.slice(cursor, token.start)} `;
    cursor = token.end;
  }
  content += input.slice(cursor);
  content = content
    .replace(/\s+/g, " ")
    .replace(/ ([,;.])/g, "$1")
    .trim();

  return {
    content,
    tokens,
    due: resolveDue(lastDate ? when : null, lastRepeat ? repeat : null, today),
    priority,
    projectId,
    labels: labelNames,
  };
}

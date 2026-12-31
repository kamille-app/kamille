/**
 * Todoist's filter query language, for saved filters. Safe to import from
 * client code, so the filter dialog can check a query as it is typed.
 *
 * A query is one or more lists separated by `,`; each list shows as its own
 * group, headed by its query text, as Todoist shows it. Within a list, `|`
 * is OR, `&` is AND (it binds tighter), `!` is NOT, and parentheses group.
 * A backslash takes the next character literally (`#Rock \& Roll`).
 *
 * Supported terms (case doesn't matter, `*` is a wildcard in names):
 * - `#Project`, `##Project` (with its sub-projects), `/Section`, `@label`,
 *   `no labels`
 * - `p1`..`p4`, `priority 1`..`priority 4`, `no priority`
 * - `today`, `tomorrow`, `yesterday`, `overdue` / `od`, `no date`,
 *   `no time`, `recurring`, `N days` / `next N days`, a bare date
 * - `date:` / `due:` with `before:` / `after:` variants, `deadline:` with
 *   the same variants, `no deadline`, `created:` with the same variants;
 *   dates as `today`, `tomorrow`, `yesterday`, a weekday, `YYYY-MM-DD`,
 *   `Jan 3`, `3 Jan` or `1/3` (month first)
 * - `search: text`, `subtask`, `view all` / `all`
 * - `assigned`, `assigned to: …`, `assigned by: …`, `shared` match nothing
 *   and `no assignee` matches everything, since Kamille tasks have no
 *   assignees or collaborators
 *
 * Anything else is an error that names the term, rather than a silent
 * empty list.
 */

/** The same numbers as in api/server/src/filter_reads/direct.rs. */
const MAX_LISTS = 32;
const MAX_TERMS = 100;

export class FilterQueryError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "FilterQueryError";
  }
}

export type FilterNode =
  | { kind: "or" | "and"; left: FilterNode; right: FilterNode }
  | { kind: "not"; node: FilterNode }
  | { kind: "term"; text: string };

export type FilterGroup = { title: string; node: FilterNode };

/** The fields a filter looks at; `TaskItem` has them all. */
export type FilterTask = {
  projectId: string;
  sectionId: string | null;
  parentTaskId: string | null;
  content: string;
  priority: number;
  labels: string[];
  due: { date: string; time: string | null; isRecurring: boolean } | null;
  deadline: { date: string } | null;
  createdAt: string;
};

/**
 * What a query runs against. Matched project and section names are kept
 * per context object, so build a new one when the projects or sections
 * change rather than changing one in place.
 */
export type FilterContext = {
  /** The user's local day, YYYY-MM-DD. */
  today: string;
  projects: { id: string; name: string; parentProjectId: string | null }[];
  sections: { id: string; name: string }[];
};

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

type Token =
  { kind: "|" | "&" | "!" | "(" | ")" } | { kind: "text"; text: string };

/** Splits a query into its comma-separated lists, keeping escapes. */
function splitLists(query: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let current = "";
  for (let index = 0; index < query.length; index++) {
    const char = query[index];
    if (char === "\\") {
      current += char + (query[index + 1] ?? "");
      index++;
      continue;
    }
    if (char === "(") depth++;
    if (char === ")") depth = Math.max(0, depth - 1);
    if (char === "," && depth === 0) {
      out.push(current);
      current = "";
      continue;
    }
    current += char;
  }
  out.push(current);
  return out;
}

function tokenize(list: string): Token[] {
  const tokens: Token[] = [];
  let text = "";
  const flush = () => {
    const trimmed = text.trim();
    if (trimmed) {
      tokens.push({ kind: "text", text: trimmed });
    }
    text = "";
  };
  for (let index = 0; index < list.length; index++) {
    const char = list[index];
    if (char === "\\") {
      text += list[index + 1] ?? "";
      index++;
      continue;
    }
    if (char === "|" || char === "&" || char === "(" || char === ")") {
      flush();
      tokens.push({ kind: char });
      continue;
    }
    // `!` negates only at the start of a term.
    if (char === "!" && !text.trim()) {
      flush();
      tokens.push({ kind: "!" });
      continue;
    }
    text += char;
  }
  flush();
  return tokens;
}

function parseList(list: string, count: { terms: number }): FilterNode {
  const tokens = tokenize(list);
  let position = 0;
  const peek = () => tokens[position];

  const parseOr = (): FilterNode => {
    let node = parseAnd();
    while (peek()?.kind === "|") {
      position++;
      node = { kind: "or", left: node, right: parseAnd() };
    }
    return node;
  };
  const parseAnd = (): FilterNode => {
    let node = parseUnary();
    while (peek()?.kind === "&") {
      position++;
      node = { kind: "and", left: node, right: parseUnary() };
    }
    return node;
  };
  const parseUnary = (): FilterNode => {
    const token = peek();
    if (!token) {
      throw new FilterQueryError("The query ends where a term was expected.");
    }
    if (token.kind === "!") {
      position++;
      return { kind: "not", node: parseUnary() };
    }
    if (token.kind === "(") {
      position++;
      const node = parseOr();
      if (peek()?.kind !== ")") {
        throw new FilterQueryError("A parenthesis isn't closed.");
      }
      position++;
      return node;
    }
    if (token.kind === "text") {
      position++;
      count.terms++;
      if (count.terms > MAX_TERMS) {
        throw new FilterQueryError(
          `A query can have at most ${MAX_TERMS} terms.`
        );
      }
      checkTerm(token.text);
      return { kind: "term", text: token.text };
    }
    throw new FilterQueryError(`"${token.kind}" is in the wrong place.`);
  };

  const node = parseOr();
  if (position < tokens.length) {
    const token = tokens[position];
    throw new FilterQueryError(
      token.kind === ")"
        ? "There's a closing parenthesis without an opening one."
        : `"${token.kind === "text" ? token.text : token.kind}" is in the wrong place.`
    );
  }
  return node;
}

/**
 * Parses a query into its lists. Throws FilterQueryError with a message
 * for people when Kamille can't read it.
 */
export function parseFilterQuery(query: string): FilterGroup[] {
  if (!query.trim()) {
    throw new FilterQueryError("Write a query, like today | overdue.");
  }
  const lists = splitLists(query);
  if (lists.length > MAX_LISTS) {
    throw new FilterQueryError(`A query can have at most ${MAX_LISTS} lists.`);
  }
  const count = { terms: 0 };
  return lists.map((list) => {
    const title = list.trim();
    if (!title) {
      throw new FilterQueryError("A comma has no list after it.");
    }
    return {
      title: title.replace(/\\(.)/g, "$1"),
      node: parseList(list, count),
    };
  });
}

/** The error message for a query, or null when Kamille can read it. */
export function filterQueryError(query: string): string | null {
  try {
    parseFilterQuery(query);
    return null;
  } catch (error) {
    return error instanceof FilterQueryError ? error.message : "Bad query";
  }
}

// ---------------------------------------------------------------------------
// Dates
// ---------------------------------------------------------------------------

const MONTHS = [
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
const WEEKDAYS = ["sun", "mon", "tue", "wed", "thu", "fri", "sat"];

function parseDay(day: string): Date {
  const [year, month, date] = day.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, date));
}

function formatDay(value: Date): string {
  return value.toISOString().slice(0, 10);
}

function addDays(day: string, days: number): string {
  const value = parseDay(day);
  value.setUTCDate(value.getUTCDate() + days);
  return formatDay(value);
}

function validDay(year: number, month: number, date: number): string | null {
  const value = new Date(Date.UTC(year, month - 1, date));
  if (
    value.getUTCFullYear() !== year ||
    value.getUTCMonth() !== month - 1 ||
    value.getUTCDate() !== date
  ) {
    return null;
  }
  return formatDay(value);
}

function monthIndex(word: string): number {
  const prefix = word.slice(0, 3);
  const index = MONTHS.indexOf(prefix);
  return word.length >= 3 && index >= 0 ? index + 1 : 0;
}

/**
 * A day as Todoist writes one in a query, or null. A date without a year
 * is the next one on or after today, as in Todoist.
 */
export function parseFilterDate(text: string, today: string): string | null {
  const value = text.trim().toLowerCase().replace(/\s+/g, " ");
  if (value === "today") return today;
  if (value === "tomorrow" || value === "tom") return addDays(today, 1);
  if (value === "yesterday") return addDays(today, -1);

  const weekday = WEEKDAYS.indexOf(value.replace(/^next /, "").slice(0, 3));
  if (
    weekday >= 0 &&
    /^(next )?(sun|mon|tue|wed|thu|fri|sat)[a-z]*$/.test(value)
  ) {
    const current = parseDay(today).getUTCDay();
    let ahead = (weekday - current + 7) % 7;
    if (ahead === 0 && value.startsWith("next ")) ahead = 7;
    return addDays(today, ahead);
  }

  let match = /^(\d{4})-(\d{1,2})-(\d{1,2})$/.exec(value);
  if (match) {
    return validDay(Number(match[1]), Number(match[2]), Number(match[3]));
  }

  let month = 0;
  let date = 0;
  let year: number | null = null;
  match = /^([a-z]+)\.? (\d{1,2})(?:st|nd|rd|th)?,?(?: (\d{4}))?$/.exec(value);
  if (match && monthIndex(match[1])) {
    month = monthIndex(match[1]);
    date = Number(match[2]);
    year = match[3] ? Number(match[3]) : null;
  }
  match = /^(\d{1,2})(?:st|nd|rd|th)? ([a-z]+)\.?(?: (\d{4}))?$/.exec(value);
  if (!month && match && monthIndex(match[2])) {
    month = monthIndex(match[2]);
    date = Number(match[1]);
    year = match[3] ? Number(match[3]) : null;
  }
  match = /^(\d{1,2})\/(\d{1,2})(?:\/(\d{2,4}))?$/.exec(value);
  if (!month && match) {
    month = Number(match[1]);
    date = Number(match[2]);
    year = match[3]
      ? Number(match[3].length === 2 ? `20${match[3]}` : match[3])
      : null;
  }
  if (!month) {
    return null;
  }
  if (year !== null) {
    return validDay(year, month, date);
  }
  const thisYear = Number(today.slice(0, 4));
  const candidate = validDay(thisYear, month, date);
  if (candidate && candidate >= today) {
    return candidate;
  }
  return validDay(thisYear + 1, month, date) ?? candidate;
}

// ---------------------------------------------------------------------------
// Terms
// ---------------------------------------------------------------------------

type Matcher = (task: FilterTask, context: FilterContext) => boolean;

function normal(text: string): string {
  return text.trim().toLowerCase().replace(/\s+/g, " ");
}

/**
 * Matches a name against a pattern where `*` stands for anything. The name
 * must start with the text before the first `*` and end with the text after
 * the last one; each piece in between is found, in order, after the one
 * before it. Taking the earliest place for each piece never loses a match,
 * so this takes at most the pattern's length times the name's, however
 * many stars there are (a RegExp of `.*` pieces can take exponential time).
 */
export function nameMatcher(pattern: string): (name: string) => boolean {
  const wanted = normal(pattern);
  if (!wanted.includes("*")) {
    return (name) => normal(name) === wanted;
  }
  const parts = wanted.split("*");
  const head = parts[0];
  const tail = parts[parts.length - 1];
  const middle = parts.slice(1, -1).filter((part) => part !== "");
  return (raw) => {
    const name = normal(raw);
    const end = name.length - tail.length;
    if (end < head.length || !name.startsWith(head) || !name.endsWith(tail)) {
      return false;
    }
    let position = head.length;
    for (const part of middle) {
      const found = name.indexOf(part, position);
      if (found < 0 || found + part.length > end) {
        return false;
      }
      position = found + part.length;
    }
    return true;
  };
}

type DateField = (task: FilterTask) => string | null;

const dueDate: DateField = (task) => task.due?.date ?? null;
const deadlineDate: DateField = (task) => task.deadline?.date ?? null;
const createdDate: DateField = (task) => task.createdAt.slice(0, 10) || null;

function dateMatcher(
  field: DateField,
  relation: "on" | "before" | "after",
  text: string,
  term: string
): Matcher {
  const value = text.trim().toLowerCase();
  const ranged = /^(?:next )?(\d+) days?$/.exec(value);
  if (relation === "on" && ranged) {
    const days = Number(ranged[1]);
    return (task, context) => {
      const day = field(task);
      return (
        day !== null &&
        day >= context.today &&
        day < addDays(context.today, days)
      );
    };
  }
  if (value === "no date" || value === "no due date") {
    return relation === "on" ? (task) => field(task) === null : () => false;
  }
  // Checked once against a fixed day, so a bad date is an error when the
  // query is saved rather than when it runs.
  if (parseFilterDate(value, "2026-01-01") === null) {
    throw new FilterQueryError(`Kamille can't read the date in "${term}".`);
  }
  const targets = perContext((context) =>
    parseFilterDate(value, context.today)
  );
  return (task, context) => {
    const day = field(task);
    const target = targets(context);
    if (day === null || target === null) {
      return false;
    }
    if (relation === "before") return day < target;
    if (relation === "after") return day > target;
    return day === target;
  };
}

const PRIORITY_WORDS: Record<string, number> = {
  p1: 4,
  p2: 3,
  p3: 2,
  p4: 1,
  "priority 1": 4,
  "priority 2": 3,
  "priority 3": 2,
  "priority 4": 1,
  "no priority": 1,
};

function projectIdsMatching(
  context: FilterContext,
  matches: (name: string) => boolean,
  withChildren: boolean
): Set<string> {
  const ids = new Set(
    context.projects
      .filter((project) => matches(project.name))
      .map((project) => project.id)
  );
  if (withChildren) {
    let grew = true;
    while (grew) {
      grew = false;
      for (const project of context.projects) {
        if (
          project.parentProjectId &&
          ids.has(project.parentProjectId) &&
          !ids.has(project.id)
        ) {
          ids.add(project.id);
          grew = true;
        }
      }
    }
  }
  return ids;
}

/**
 * Works a value out once per context rather than once per task. A run
 * passes one context object to every task, so the names are matched once
 * per run.
 */
function perContext<T>(
  compute: (context: FilterContext) => T
): (context: FilterContext) => T {
  const cache = new WeakMap<FilterContext, T>();
  return (context) => {
    let value = cache.get(context);
    if (value === undefined) {
      value = compute(context);
      cache.set(context, value);
    }
    return value;
  };
}

/** Each task's text, normalised once per run for every `search:` term. */
const normalContents = perContext(() => new WeakMap<FilterTask, string>());

const termCache = new Map<string, Matcher>();

function compileTerm(raw: string): Matcher {
  const cached = termCache.get(raw);
  if (cached) {
    return cached;
  }
  const matcher = buildTerm(raw);
  if (termCache.size > 500) {
    termCache.clear();
  }
  termCache.set(raw, matcher);
  return matcher;
}

function checkTerm(raw: string): void {
  compileTerm(raw);
}

function buildTerm(raw: string): Matcher {
  const text = raw.trim();
  const lower = normal(text);

  if (text.startsWith("#")) {
    const withChildren = text.startsWith("##");
    const matches = nameMatcher(text.slice(withChildren ? 2 : 1));
    const projectIds = perContext((context) =>
      projectIdsMatching(context, matches, withChildren)
    );
    return (task, context) => projectIds(context).has(task.projectId);
  }
  if (text.startsWith("/")) {
    const matches = nameMatcher(text.slice(1));
    const sectionIds = perContext(
      (context) =>
        new Set(
          context.sections
            .filter((section) => matches(section.name))
            .map((section) => section.id)
        )
    );
    return (task, context) => {
      if (!task.sectionId) return false;
      return sectionIds(context).has(task.sectionId);
    };
  }
  if (text.startsWith("@")) {
    const matches = nameMatcher(text.slice(1));
    const seen = perContext(() => new Map<string, boolean>());
    return (task, context) => {
      const known = seen(context);
      return task.labels.some((label) => {
        let hit = known.get(label);
        if (hit === undefined) {
          hit = matches(label);
          known.set(label, hit);
        }
        return hit;
      });
    };
  }

  if (lower in PRIORITY_WORDS) {
    const priority = PRIORITY_WORDS[lower];
    return (task) => task.priority === priority;
  }

  switch (lower) {
    case "view all":
    case "all":
      return () => true;
    case "no labels":
    case "no label":
      return (task) => task.labels.length === 0;
    case "today":
    case "tomorrow":
    case "yesterday":
      return dateMatcher(dueDate, "on", lower, text);
    case "overdue":
    case "od":
      return (task, context) => {
        const day = dueDate(task);
        return day !== null && day < context.today;
      };
    case "no date":
    case "no due date":
      return (task) => task.due === null;
    case "no time":
      return (task) => task.due !== null && task.due.time === null;
    case "recurring":
      return (task) => task.due?.isRecurring === true;
    case "no deadline":
      return (task) => task.deadline === null;
    case "subtask":
    case "subtasks":
      return (task) => task.parentTaskId !== null;
    case "no assignee":
      return () => true;
    case "assigned":
    case "shared":
      return () => false;
  }

  if (/^assigned (to|by):/.test(lower) || /^added by:/.test(lower)) {
    // Kamille tasks have no assignees or collaborators. Your own tasks
    // count as added by you.
    if (/^added by: ?me$/.test(lower)) {
      return () => true;
    }
    return () => false;
  }

  const search = /^search:\s*(.*)$/i.exec(text);
  if (search) {
    const needle = normal(search[1]);
    if (!needle) {
      throw new FilterQueryError(`"${text}" needs words to look for.`);
    }
    return (task, context) => {
      const contents = normalContents(context);
      let content = contents.get(task);
      if (content === undefined) {
        content = normal(task.content);
        contents.set(task, content);
      }
      return content.includes(needle);
    };
  }

  const dated =
    /^(date|due|deadline|created)(?: (before|after))?:\s*(.+)$/i.exec(text);
  if (dated) {
    const field =
      dated[1].toLowerCase() === "deadline"
        ? deadlineDate
        : dated[1].toLowerCase() === "created"
          ? createdDate
          : dueDate;
    const relation = (dated[2]?.toLowerCase() ?? "on") as
      "on" | "before" | "after";
    return dateMatcher(field, relation, dated[3], text);
  }

  if (/^(next )?\d+ days?$/.test(lower)) {
    return dateMatcher(dueDate, "on", lower, text);
  }
  if (parseFilterDate(lower, "2026-01-01") !== null) {
    return dateMatcher(dueDate, "on", lower, text);
  }

  throw new FilterQueryError(`Kamille doesn't understand "${text}" yet.`);
}

// ---------------------------------------------------------------------------
// Running
// ---------------------------------------------------------------------------

export function matchesFilter(
  node: FilterNode,
  task: FilterTask,
  context: FilterContext
): boolean {
  switch (node.kind) {
    case "or":
      return (
        matchesFilter(node.left, task, context) ||
        matchesFilter(node.right, task, context)
      );
    case "and":
      return (
        matchesFilter(node.left, task, context) &&
        matchesFilter(node.right, task, context)
      );
    case "not":
      return !matchesFilter(node.node, task, context);
    case "term":
      return compileTerm(node.text)(task, context);
  }
}

/**
 * Todoist's order in a filter view: most urgent first, then by due date
 * and time (undated last), then by place in the project.
 */
export function compareFilterTasks<
  T extends FilterTask & { childOrder: number; createdAt: string },
>(a: T, b: T): number {
  if (a.priority !== b.priority) return b.priority - a.priority;
  const dayA = a.due?.date ?? "9999-99-99";
  const dayB = b.due?.date ?? "9999-99-99";
  if (dayA !== dayB) return dayA < dayB ? -1 : 1;
  const timeA = a.due?.time ?? "99:99";
  const timeB = b.due?.time ?? "99:99";
  if (timeA !== timeB) return timeA < timeB ? -1 : 1;
  if (a.childOrder !== b.childOrder) return a.childOrder - b.childOrder;
  return a.createdAt < b.createdAt ? -1 : a.createdAt > b.createdAt ? 1 : 0;
}

/** Runs a query over open tasks, one group per comma-separated list. */
export function runFilterQuery<
  T extends FilterTask & { childOrder: number; createdAt: string },
>(
  query: string,
  tasks: readonly T[],
  context: FilterContext
): { title: string; tasks: T[] }[] {
  return parseFilterQuery(query).map((group) => ({
    title: group.title,
    tasks: tasks
      .filter((task) => matchesFilter(group.node, task, context))
      .sort(compareFilterTasks),
  }));
}

/*
 * Finding tags in a page nobody checked, in time that grows with its length
 * and not with its square. Pure.
 *
 * A pattern like /<script[^>]*>[\s\S]*?<\/script>/ reads to the end of the
 * page for every "<script" that has no end, so a page of nothing else keeps
 * the server busy for minutes. Here an end that was not found once is not
 * looked for again. New code that reads a page should use this file, and a
 * pattern only for a short piece of it.
 */

/** Why a page was not read to its end. */
export type CutShort =
  /** Its time was over. On a busy server that can happen to a good page. */
  | "time"
  /** There is more to read than any real page has. It always will be. */
  | "size";

export class PageCutShortError extends Error {
  override name = "PageCutShortError";

  constructor(readonly reason: CutShort) {
    super(`The page was not read to its end (${reason})`);
  }
}

/**
 * What one page may cost. Everything that turns a piece of the page into text
 * takes it, because the same piece can be asked for many times: under several
 * names, from several elements around it, for several fields.
 */
export type PageBudget = {
  /** Throws once the time is over. */
  check: () => void;
  /** Counts text that is read, and throws when it is too much in all. */
  read: (characters: number) => void;
};

/**
 * Over twice the longest page. A real one is read twice at most: as JSON and
 * then field by field. One long text in many fields is read for each of them,
 * and every time takes about 10 MB until the engine cleans up.
 */
const MAX_READ = 8_000_000;

export function pageBudget(
  ms: number,
  now: () => number = () => performance.now()
): PageBudget {
  const end = now() + ms;
  let left = MAX_READ;
  const check = () => {
    if (now() > end) {
      throw new PageCutShortError("time");
    }
  };
  return {
    check,
    read: (characters) => {
      left -= characters;
      if (left < 0) {
        throw new PageCutShortError("size");
      }
      check();
    },
  };
}

/** Remembers that there is no further match, so the end is reached once. */
function finder(source: string, pattern: RegExp) {
  let missing = false;
  return (from: number): { start: number; end: number } | null => {
    if (missing) {
      return null;
    }
    pattern.lastIndex = from;
    const match = pattern.exec(source);
    if (!match) {
      missing = true;
      return null;
    }
    return { start: match.index, end: pattern.lastIndex };
  };
}

export type Element = { attrs: string; body: string };

/** Every `<name ...>...</name>`, in page order, up to the first close tag. */
export function* elements(
  source: string,
  name: "script" | "title"
): Generator<Element> {
  const nextOpen = finder(source, new RegExp(`<${name}\\b`, "gi"));
  const nextClose = finder(source, new RegExp(`</${name}\\s*>`, "gi"));
  let at = 0;
  while (true) {
    const open = nextOpen(at);
    const bodyStart = open ? source.indexOf(">", open.end) + 1 : 0;
    const close = bodyStart > 0 ? nextClose(bodyStart) : null;
    if (!open || !close) {
      return;
    }
    yield {
      attrs: source.slice(open.end, bodyStart - 1),
      body: source.slice(bodyStart, close.start),
    };
    at = close.end;
  }
}

/** The attributes of every `<name ...>`, in page order. */
export function* tagAttrs(source: string, name: "meta"): Generator<string> {
  const nextOpen = finder(source, new RegExp(`<${name}\\b`, "gi"));
  let at = 0;
  while (true) {
    const open = nextOpen(at);
    const end = open ? source.indexOf(">", open.end) : -1;
    if (!open || end === -1) {
      return;
    }
    yield source.slice(open.end, end);
    at = end + 1;
  }
}

/**
 * `text` with a space for each span that starts with `open` (a pattern with
 * the "g" flag). `endOf` gives where the span ends, or -1 for no end; the
 * text then stays as it is. It stops at `max` characters: a page can have
 * hundreds of thousands of spans, and their pieces take far more memory than
 * the text that is kept.
 */
function dropSpans(
  text: string,
  open: RegExp,
  endOf: (from: number, name: string) => number,
  max = Infinity
): string {
  const parts: string[] = [];
  let kept = 0;
  let length = 0;
  open.lastIndex = 0;
  for (let match = open.exec(text); match; match = open.exec(text)) {
    const end = endOf(open.lastIndex, (match[1] ?? "").toLowerCase());
    if (end !== -1) {
      parts.push(text.slice(kept, match.index));
      length += match.index - kept + 1;
      if (length > max) {
        return parts.join(" ").slice(0, max);
      }
      kept = end;
      open.lastIndex = end;
    }
  }
  if (kept > 0) {
    parts.push(text.slice(kept));
  }
  return (kept > 0 ? parts.join(" ") : text).slice(0, max);
}

function endAfter(text: string, mark: string) {
  let missing = false;
  return (from: number): number => {
    const at = missing ? -1 : text.indexOf(mark, from);
    missing = at === -1;
    return missing ? -1 : at + mark.length;
  };
}

export const dropComments = (text: string): string =>
  dropSpans(text, /<!--/g, endAfter(text, "-->"));

export const dropTags = (text: string, max?: number): string =>
  dropSpans(text, /<[a-z!/?]/gi, endAfter(text, ">"), max);

/** Without scripts, styles and the like, contents included. */
export function dropHiddenElements(text: string): string {
  const closers = new Map<string, ReturnType<typeof finder>>();
  return dropSpans(
    text,
    /<(script|style|noscript|template)\b/gi,
    (from, name) => {
      const closer =
        closers.get(name) ?? finder(text, new RegExp(`</${name}\\s*>`, "gi"));
      closers.set(name, closer);
      return closer(from)?.end ?? -1;
    }
  );
}

export type Tag = {
  name: string;
  closing: boolean;
  attrs: string;
  /** Where its "<" is, and the first character after its ">". */
  start: number;
  end: number;
};

/** A tag with more quotes than this is a broken one. */
const MAX_QUOTES_IN_TAG = 2000;
/** No tag a recipe is in has nearly as many. */
const MAX_ATTRIBUTES = 100;

export function readAttrs(source: string): Record<string, string> {
  const attrs: Record<string, string> = {};
  let count = 0;
  for (const match of source.matchAll(
    /([a-zA-Z_:][-a-zA-Z0-9_:.]*)(?:\s*=\s*(?:"([^"]*)"|'([^']*)'|([^\s"'>]+)))?/g
  )) {
    const name = match[1]!.toLowerCase();
    if (!(name in attrs)) {
      attrs[name] = match[2] ?? match[3] ?? match[4] ?? "";
    }
    if (++count >= MAX_ATTRIBUTES) {
      break;
    }
  }
  return attrs;
}

/**
 * Every open and close tag in page order, for a page read as markup: a ">"
 * inside quotes does not end a tag, and comments and the contents of scripts
 * and styles are left out.
 */
export function* tags(source: string, budget: PageBudget): Generator<Tag> {
  const nextTag = finder(source, /<(?:!--|\/?[a-zA-Z][a-zA-Z0-9-]*)/g);
  const commentEnd = endAfter(source, "-->");
  const rawEnd = {
    script: finder(source, /<\/script\s*>/gi),
    style: finder(source, /<\/style\s*>/gi),
  };
  const lastEnd = source.lastIndexOf(">");
  const lastQuote = {
    '"': source.lastIndexOf('"'),
    "'": source.lastIndexOf("'"),
  };
  let at = 0;
  let count = 0;
  while (true) {
    if (++count % 100 === 0) {
      budget.check();
    }
    const open = nextTag(at);
    if (!open || open.end > lastEnd) {
      return;
    }
    at = open.end;
    if (source.startsWith("<!--", open.start)) {
      at = Math.max(at, commentEnd(at));
      continue;
    }
    const end = tagEnd(source, open.end, lastQuote);
    if (end < 0) {
      // Left out, as if it were not a tag. The next one can read it all again.
      budget.read(-end - open.end);
      continue;
    }
    at = end;
    const closing = source[open.start + 1] === "/";
    const name = source
      .slice(open.start + (closing ? 2 : 1), open.end)
      .toLowerCase();
    yield {
      name,
      closing,
      attrs: source.slice(open.end, end - 1),
      start: open.start,
      end,
    };
    if (!closing && (name === "script" || name === "style")) {
      at = rawEnd[name](at)?.start ?? at;
    }
  }
}

/**
 * After its ">", or for a broken tag how far it was read, below zero.
 * `lastQuote` keeps one quote without a pair from being looked for each time.
 */
function tagEnd(
  source: string,
  from: number,
  lastQuote: Record<string, number>
): number {
  const mark = /[>"']/g;
  mark.lastIndex = from;
  for (let quotes = 0; quotes <= MAX_QUOTES_IN_TAG; quotes++) {
    const match = mark.exec(source);
    if (!match) {
      return -source.length;
    }
    if (match[0] === ">") {
      return mark.lastIndex;
    }
    if (match.index === lastQuote[match[0]]) {
      return -mark.lastIndex;
    }
    mark.lastIndex = source.indexOf(match[0], mark.lastIndex) + 1;
  }
  return -mark.lastIndex;
}

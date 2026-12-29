import { SHELVES, isShelf, type ShelfId } from "@/components/books/shelves";
import { formatAppCalendarDate } from "@/lib/datetime";
import type { ReadingStatus } from "@/lib/reading/constants";
import { plainNumberMessage, readTypedNumber } from "@/lib/typed-number";

export const PROGRESS_MODE_KEY = "kamille.books.progress-mode";

export type ProgressMode = "pages" | "percent";

export type ReadingSessionView = {
  id: string;
  startedOn: string | null;
  finishedOn: string | null;
  progressPages: number | null;
  progressSeconds: number | null;
  progressPercent: number | null;
  version: number;
};

export type ReadingEntryView = {
  id: string;
  status: ReadingStatus;
  rating: number | null;
  review: string | null;
  version: number;
  hardcoverLinked?: boolean;
  book: {
    id: string;
    hardcoverBookId: number;
    title: string;
    authors: string[];
    pageCount: number | null;
    year: number | null;
    slug: string | null;
    coverFileId: string | null;
    coverSourceUrl: string | null;
    coverUrl: string | null;
  };
  sessions: ReadingSessionView[];
};

export type SearchHit = {
  hardcoverId: number;
  title: string;
  authors: string[];
  year: number | null;
  coverUrl: string | null;
  pages: number | null;
};

export type HardcoverAccountView = {
  providerSlug: string;
  status: string;
  lastSyncedAt: string | null;
  lastError?: string | null;
  provider?: { displayName?: string | null } | null;
};

export type Draft = {
  id: string;
  version: number;
  sessionId: string | null;
  sessionVersion: number | null;
  status: ShelfId;
  rating: number | null;
  review: string;
  pages: string;
  percent: string;
  startedOn: string;
  finishedOn: string;
  pageCount: number | null;
  /**
   * The answer to "When did you finish?" for a book moved straight to Read:
   * a day, or null for one the user doesn't remember. Sent with the status.
   */
  finishAnswer?: string | null;
  /**
   * The progress from before the field was edited. Each pause while typing
   * saves what is there, so "1,200" leaves page 1 behind unless this goes back.
   */
  progressBefore?: string;
};

export type EntryPatch = {
  status?: ShelfId;
  finishedOn?: string | null;
  rating?: number | null;
  review?: string | null;
};

export type SessionPatch = {
  progressPages?: number | null;
  progressPercent?: number | null;
  startedOn?: string | null;
  finishedOn?: string | null;
};

export function shelfLabel(status: string): string {
  return SHELVES.find((shelf) => shelf.id === status)?.label ?? status;
}

export function authorLine(authors: string[]): string {
  return authors.filter((author) => author.trim().length > 0).join(", ");
}

export function activeSession(
  entry: ReadingEntryView
): ReadingSessionView | null {
  const open = entry.sessions.find((session) => session.finishedOn == null);
  return open ?? entry.sessions.at(-1) ?? null;
}

/** The day a book was last finished, or null when no read has one. */
export function lastFinishedOn(entry: ReadingEntryView): string | null {
  return entry.sessions.reduce<string | null>(
    (latest, { finishedOn }) =>
      finishedOn && (latest == null || finishedOn > latest)
        ? finishedOn
        : latest,
    null
  );
}

/**
 * Entries in the order their shelves show them. Read goes by finish date,
 * newest first, with undated books last. The other shelves keep the
 * server's order, the latest change first.
 */
export function inShelfOrder(entries: ReadingEntryView[]): ReadingEntryView[] {
  const read = entries
    .filter((entry) => entry.status === "read")
    .sort((a, b) =>
      (lastFinishedOn(b) ?? "").localeCompare(lastFinishedOn(a) ?? "")
    );
  return [...entries.filter((entry) => entry.status !== "read"), ...read];
}

export function progressPercent(entry: ReadingEntryView): number {
  // Whatever page was saved last, a book on Read is finished.
  if (entry.status === "read") {
    return 100;
  }
  const session = activeSession(entry);
  const total = entry.book.pageCount;
  if (session?.progressPages != null && total != null && total > 0) {
    return Math.min(100, Math.round((session.progressPages / total) * 100));
  }
  if (session?.progressPercent != null) {
    return Math.min(100, Math.round(session.progressPercent));
  }
  return 0;
}

export function progressText(
  entry: ReadingEntryView,
  mode: ProgressMode
): string {
  const total = entry.book.pageCount;
  if (mode === "pages" && total != null && entry.status !== "read") {
    const pages = activeSession(entry)?.progressPages ?? 0;
    // Past the last page, the count is from another edition.
    return pages > total ? `p. ${pages}` : `p. ${pages} / ${total}`;
  }
  return `${progressPercent(entry)}%`;
}

export function shelfDateLine(entry: ReadingEntryView, shelf: ShelfId): string {
  const session = activeSession(entry);
  const finishedOn = shelf === "read" ? lastFinishedOn(entry) : null;
  if (finishedOn) {
    const label = formatAppCalendarDate(finishedOn);
    return label ? `Finished ${label}` : "";
  }
  if (session?.startedOn) {
    const label = formatAppCalendarDate(session.startedOn);
    return label ? `Started ${label}` : "";
  }
  if (shelf === "read") {
    return "No finish date";
  }
  if (entry.book.pageCount != null) {
    return `${entry.book.pageCount} pages`;
  }
  return "";
}

export function hardcoverBookUrl(slug: string): string {
  return `https://hardcover.app/books/${encodeURIComponent(slug)}`;
}

export function toDraft(entry: ReadingEntryView): Draft {
  const session = activeSession(entry);
  return {
    id: entry.id,
    version: entry.version,
    sessionId: session?.id ?? null,
    sessionVersion: session?.version ?? null,
    status: isShelf(entry.status) ? entry.status : "want_to_read",
    rating: entry.rating,
    review: entry.review ?? "",
    pages: session?.progressPages != null ? String(session.progressPages) : "",
    percent:
      session?.progressPercent != null ? String(session.progressPercent) : "",
    startedOn: session?.startedOn ?? "",
    finishedOn: session?.finishedOn ?? "",
    pageCount: entry.book.pageCount,
  };
}

/** Books pass a thousand pages, so "1.000" is as unclear as "1,000". */
function wholeNumber(value: string): number | null | undefined {
  const parsed = readTypedNumber(value, "amount");
  return parsed == null || Number.isInteger(parsed) ? parsed : undefined;
}

function percentNumber(value: string): number | null | undefined {
  const parsed = readTypedNumber(value);
  return parsed == null || parsed <= 100 ? parsed : undefined;
}

/** Why the typed progress is not saved, or null when it can be. */
export function progressProblem(draft: Draft): string | null {
  const typed = draft.pageCount != null ? draft.pages : draft.percent;
  const kind = draft.pageCount != null ? "amount" : "number";
  if (readTypedNumber(typed, kind) === undefined) {
    return `Progress isn't saved. ${
      draft.pageCount != null
        ? plainNumberMessage("the page", "1500")
        : plainNumberMessage("the percentage", "50 or 12.5")
    }`;
  }
  if (draft.pageCount != null) {
    return wholeNumber(draft.pages) === undefined
      ? "Progress isn't saved: enter a whole page number"
      : null;
  }
  return percentNumber(draft.percent) === undefined
    ? "Progress isn't saved: enter a percentage from 0 to 100"
    : null;
}

export function entryChanges(saved: Draft, draft: Draft): EntryPatch | null {
  const patch: EntryPatch = {};
  if (draft.status !== saved.status) {
    patch.status = draft.status;
    if (draft.status === "read" && draft.finishAnswer !== undefined) {
      patch.finishedOn = draft.finishAnswer;
    }
  }
  if (draft.rating !== saved.rating) {
    patch.rating = draft.rating;
  }
  const review = draft.review.trim();
  if (review !== saved.review.trim()) {
    patch.review = review.length > 0 ? review : null;
  }
  return Object.keys(patch).length > 0 ? patch : null;
}

export function sessionChanges(
  saved: Draft,
  draft: Draft
): SessionPatch | null {
  const patch: SessionPatch = {};
  const refused = progressProblem(draft) !== null;
  if (draft.pageCount != null) {
    const typed = refused ? (draft.progressBefore ?? saved.pages) : draft.pages;
    const pages = wholeNumber(typed);
    if (typed !== saved.pages && pages !== undefined) {
      patch.progressPages = pages;
    }
  } else {
    const typed = refused
      ? (draft.progressBefore ?? saved.percent)
      : draft.percent;
    const percent = percentNumber(typed);
    if (typed !== saved.percent && percent !== undefined) {
      patch.progressPercent = percent;
    }
  }
  if (draft.startedOn !== saved.startedOn) {
    patch.startedOn = draft.startedOn === "" ? null : draft.startedOn;
  }
  if (draft.finishedOn !== saved.finishedOn) {
    patch.finishedOn = draft.finishedOn === "" ? null : draft.finishedOn;
  }
  return Object.keys(patch).length > 0 ? patch : null;
}

const SESSION_DRAFT_FIELDS = [
  "pages",
  "percent",
  "startedOn",
  "finishedOn",
] as const;

/**
 * Session fields belong to the session they were loaded from. After an
 * entry save, the draft takes the server session (a status change can
 * open a new read or finish the current one). A field the user edited
 * since `before` is kept so it is sent to that session.
 */
export function adoptServerSession(
  before: Draft,
  server: Draft,
  live: Draft
): Draft {
  const next: Draft = {
    ...live,
    version: server.version,
    sessionId: server.sessionId,
    sessionVersion: server.sessionVersion,
    pageCount: server.pageCount,
    // Answered for the status just saved.
    finishAnswer: live.status === server.status ? undefined : live.finishAnswer,
    // It was the progress of the read before this one.
    progressBefore:
      server.sessionId === before.sessionId ? live.progressBefore : undefined,
  };
  for (const field of SESSION_DRAFT_FIELDS) {
    next[field] = live[field] !== before[field] ? live[field] : server[field];
  }
  return next;
}

export function booksShelfSearch(shelf: ShelfId): {
  to: "/dashboard/books";
  search: { shelf: ShelfId };
} {
  return { to: "/dashboard/books", search: { shelf } };
}

/** The address of a book whose details cover the page on a small screen. */
export function booksDetailSearch(
  shelf: ShelfId,
  book: string
): {
  to: "/dashboard/books";
  search: { shelf: ShelfId; book: string; detail: "open" };
} {
  return { to: "/dashboard/books", search: { shelf, book, detail: "open" } };
}

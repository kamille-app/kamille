import type { ParsedGoodreadsRow } from "@/lib/reading/goodreads-csv";
import type { ReadingStatus } from "@/lib/reading/constants";
import {
  type BookImportSource,
  STORYGRAPH_STATUSES,
} from "@/lib/reading/import-source";

/** What is in the file and is not imported, by the service it is from. */
export const IMPORT_TAGS_NOTES: Record<BookImportSource, string> = {
  goodreads:
    "Other Goodreads shelves are not imported. Only the exclusive shelf is used.",
  storygraph:
    "StoryGraph tags, moods and content warnings are not imported. For a book you read more than once, only the latest read is kept.",
};

export type GoodreadsRowKind = "new" | "already" | "unmatched" | "invalid";

export type StoredGoodreadsRow = {
  rowNumber: number;
  title: string;
  author: string;
  kind: GoodreadsRowKind;
  status: ReadingStatus | null;
  customShelf: string | null;
  rating: number | null;
  finishedOn: string | null;
  /** Only of StoryGraph, and only when it is known. */
  startedOn?: string;
  addedOn: string | null;
  review: string | null;
  reviewHasSpoilers: boolean;
  privateNotes: string | null;
  owned: boolean;
  hardcoverBookId: number | null;
  invalidReason: string | null;
};

export type GoodreadsPreviewRow = {
  rowNumber: number;
  title: string;
  author: string;
  kind: GoodreadsRowKind;
  shelf: string | null;
  customShelf: string | null;
  rating: number | null;
  finishedOn: string | null;
  hasReview: boolean;
  invalidReason: string | null;
};

export type GoodreadsPreviewCounts = {
  total: number;
  new: number;
  already: number;
  unmatched: number;
  invalid: number;
};

export type GoodreadsPreview = {
  id: string;
  counts: GoodreadsPreviewCounts;
  /** New books the push will also add to Hardcover. 0 when not connected. */
  hardcoverAdds: number;
  /** A connected Hardcover account receives the import. */
  syncsToHardcover: boolean;
  tagsNote: string;
  rows: GoodreadsPreviewRow[];
};

const SHELF_LABEL: Record<string, string> = {
  read: "Read",
  currently_reading: "Currently reading",
  want_to_read: "Want to read",
  paused: "Paused",
  did_not_finish: "Did not finish",
};

const EXCLUSIVE: Record<string, ReadingStatus> = {
  read: "read",
  "currently-reading": "currently_reading",
  "to-read": "want_to_read",
};

export function mapExclusiveShelf(shelf: string): {
  status: ReadingStatus;
  customShelf: string | null;
} {
  const status = EXCLUSIVE[shelf.trim().toLowerCase()];
  if (status) {
    return { status, customShelf: null };
  }
  return { status: "want_to_read", customShelf: shelf.trim() };
}

const mapStatus = (row: ParsedGoodreadsRow, source: BookImportSource) =>
  source === "storygraph"
    ? // Any other makes the row invalid.
      {
        status: STORYGRAPH_STATUSES[row.exclusiveShelf] ?? null,
        customShelf: null,
      }
    : row.exclusiveShelf
      ? mapExclusiveShelf(row.exclusiveShelf)
      : { status: null, customShelf: null };

/**
 * Classifies rows. Nothing here is written. A second row for a book the
 * file already plans to add is "already", so a repeated id cannot create
 * two shelf rows.
 */
export function planGoodreadsRows(
  rows: readonly ParsedGoodreadsRow[],
  matches: ReadonlyMap<number, number>,
  onShelf: ReadonlySet<number>,
  source: BookImportSource = "goodreads"
): StoredGoodreadsRow[] {
  const seen = new Set<number>(onShelf);
  return rows.map((row) => {
    const mapped = mapStatus(row, source);
    const base = {
      rowNumber: row.rowNumber,
      title: row.title,
      author: row.author,
      status: row.invalidReason ? null : mapped.status,
      customShelf: row.invalidReason ? null : mapped.customShelf,
      rating: row.rating,
      finishedOn:
        !row.invalidReason && mapped.status === "read" ? row.dateRead : null,
      ...(row.dateStarted && { startedOn: row.dateStarted }),
      addedOn: row.dateAdded,
      review: row.review,
      reviewHasSpoilers: row.spoiler,
      privateNotes: row.privateNotes,
      owned: row.owned,
      invalidReason: row.invalidReason,
    };
    if (row.invalidReason) {
      return {
        ...base,
        kind: "invalid" as const,
        hardcoverBookId: null,
      };
    }
    const hardcoverBookId = matches.get(row.rowNumber) ?? null;
    if (hardcoverBookId == null) {
      return { ...base, kind: "unmatched" as const, hardcoverBookId: null };
    }
    if (seen.has(hardcoverBookId)) {
      return { ...base, kind: "already" as const, hardcoverBookId };
    }
    seen.add(hardcoverBookId);
    return { ...base, kind: "new" as const, hardcoverBookId };
  });
}

export function countGoodreadsRows(
  rows: readonly Pick<StoredGoodreadsRow, "kind">[]
): GoodreadsPreviewCounts {
  const counts = {
    total: rows.length,
    new: 0,
    already: 0,
    unmatched: 0,
    invalid: 0,
  };
  for (const row of rows) {
    counts[row.kind] += 1;
  }
  return counts;
}

export function presentGoodreadsRow(
  row: StoredGoodreadsRow
): GoodreadsPreviewRow {
  return {
    rowNumber: row.rowNumber,
    title: row.title,
    author: row.author,
    kind: row.kind,
    shelf: row.status ? (SHELF_LABEL[row.status] ?? null) : null,
    customShelf: row.customShelf,
    rating: row.rating,
    finishedOn: row.finishedOn,
    hasReview: row.review != null,
    invalidReason: row.invalidReason,
  };
}

export function hardcoverLibrarySentence(count: number): string {
  const books = count === 1 ? "book" : "books";
  return `${count} ${books} will also be added to your Hardcover library`;
}

export type GoodreadsImportProgress = {
  total: number;
  done: number;
  imported: number;
  already: number;
  unmatched: number;
  invalid: number;
  failed: number;
  cursor: number;
};

export type GoodreadsImportFailure = {
  rowNumber: number;
  title: string;
  reason: string;
};

export type GoodreadsImportSummary = GoodreadsImportProgress & {
  failures: GoodreadsImportFailure[];
};

export function emptyImportProgress(total: number): GoodreadsImportProgress {
  return {
    total,
    done: 0,
    imported: 0,
    already: 0,
    unmatched: 0,
    invalid: 0,
    failed: 0,
    cursor: 0,
  };
}

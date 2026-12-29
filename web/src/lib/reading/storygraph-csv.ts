/**
 * The StoryGraph library export (Manage Account → Export StoryGraph Library).
 *
 * The header, and what is marked with +, were checked against a real export of
 * December 2026. The rest is what this file believes, and was not in it.
 *
 * Header +:
 * Title, Authors, Contributors, ISBN/UID, Format, Read Status, Date Added,
 * Last Date Read, Dates Read, Read Count, Moods, Pace, Character- or
 * Plot-Driven?, Strong Character Development?, Loveable Characters?, Diverse
 * Characters?, Flawed Characters?, Star Rating, Review, Content Warnings,
 * Content Warning Description, Tags, Owned?
 *
 * Values. Any but the title and the status can be empty: nothing, or `""` +.
 * - Authors: names separated by commas +. One can be there twice +.
 * - ISBN/UID: an ISBN-13 +, or empty +, mostly of digital books. An ISBN-10,
 *   or an id of StoryGraph's own.
 * - Read Status: read +, currently-reading +, to-read +, did-not-finish or
 *   paused.
 * - Dates: YYYY/MM/DD +. YYYY-MM-DD is read too. A book can be added after
 *   the day it was read +.
 * - Dates Read: one date, on which the read ended +. Or `start-end` ranges
 *   separated by commas, either side of which can be empty.
 * - Star Rating: with a decimal, as 3.0 +. In quarters from 0.25 to 5, and 0
 *   for no rating.
 * - Review: can hold HTML.
 * - Owned?: No +, or Yes.
 *
 * Only `STORYGRAPH_REQUIRED_COLUMNS` have to be there. Unknown columns, and
 * those not named in `Column`, are ignored.
 */
import {
  calendarDay,
  checkRowCount,
  type ExportTable,
  GOODREADS_RAW_TEXT_MAX,
  GOODREADS_TEXT_MAX,
  goodreadsRichText,
  GoodreadsCsvError,
  normalizeExportIsbn,
  type ParsedGoodreadsRow,
} from "@/lib/reading/goodreads-csv";
import { STORYGRAPH_STATUSES } from "@/lib/reading/import-source";

export const STORYGRAPH_REQUIRED_COLUMNS = [
  "Title",
  "Authors",
  "ISBN/UID",
  "Read Status",
] as const;

type Column =
  | (typeof STORYGRAPH_REQUIRED_COLUMNS)[number]
  | "Date Added"
  | "Last Date Read"
  | "Dates Read"
  | "Star Rating"
  | "Review"
  | "Owned?";

export function isStorygraphTable({ columns }: ExportTable): boolean {
  return STORYGRAPH_REQUIRED_COLUMNS.every((name) => columns.has(name));
}

export function parseStorygraphTable(table: ExportTable): ParsedGoodreadsRow[] {
  const missing = STORYGRAPH_REQUIRED_COLUMNS.filter(
    (name) => !table.columns.has(name)
  );
  if (missing.length > 0) {
    throw new GoodreadsCsvError(
      `This file is not a StoryGraph library export. Missing ${missing.join(", ")}.`
    );
  }
  checkRowCount(table.rows);
  return table.rows.map((row, index) =>
    parseRow(row, table.columns, index + 2)
  );
}

function parseRow(
  row: string[],
  columns: Map<string, number>,
  rowNumber: number
): ParsedGoodreadsRow {
  const cell = (name: Column) =>
    (row[columns.get(name) ?? -1] ?? "")
      // Postgres refuses a zero character, and with it the whole import.
      .replaceAll("\0", "")
      .trim();
  const title = cell("Title");
  const status = cell("Read Status").toLowerCase();
  const rating = parseRating(cell("Star Rating"));
  const dateAdded = parseDate(cell("Date Added"));
  const lastRead = parseDate(cell("Last Date Read"));
  const reads = parseReads(cell("Dates Read"));
  const rawReview = cell("Review");
  const reviewFits = rawReview.length <= GOODREADS_RAW_TEXT_MAX;
  const review = reviewFits ? goodreadsRichText(rawReview) : null;
  let invalidReason: string | null = null;
  if (!title) {
    invalidReason = "Title is missing";
  } else if (!status) {
    invalidReason = "Read Status is missing";
  } else if (!Object.hasOwn(STORYGRAPH_STATUSES, status)) {
    invalidReason = "Read Status is not one Kamille knows";
  } else if (rating === undefined) {
    invalidReason = "Star Rating is not a number from 0 to 5";
  } else if (dateAdded === undefined) {
    invalidReason = "Date Added is not a YYYY/MM/DD date";
  } else if (lastRead === undefined) {
    invalidReason = "Last Date Read is not a YYYY/MM/DD date";
  } else if (!reviewFits || (review?.length ?? 0) > GOODREADS_TEXT_MAX) {
    invalidReason = "Review is longer than 20,000 characters";
  }
  const read = chooseRead(status, reads, lastRead ?? null);
  const isbn = cell("ISBN/UID");
  return {
    rowNumber,
    bookId: "",
    title,
    author: parseAuthors(cell("Authors")),
    isbn10: normalizeExportIsbn(isbn, 10),
    isbn13: normalizeExportIsbn(isbn, 13),
    rating: rating ?? null,
    dateRead: read.finish,
    ...(read.start && { dateStarted: read.start }),
    dateAdded: dateAdded ?? null,
    exclusiveShelf: status,
    review,
    spoiler: false,
    privateNotes: null,
    owned: /^(yes|true|1)$/i.test(cell("Owned?")),
    invalidReason,
  };
}

/** Each name once. Split at the commas alone: a cell can be very long. */
function parseAuthors(value: string): string {
  const names = value.split(",").map((name) => name.trim());
  return [...new Set(names.filter(Boolean))].join(", ");
}

/** To the nearest half, and up from the middle: 4.25 is 4.5. */
function parseRating(value: string): number | null | undefined {
  if (!value) {
    return null;
  }
  const stars = /^\d(\.\d{1,4})?$/.test(value) ? Number(value) : NaN;
  if (!(stars <= 5)) {
    return undefined;
  }
  return stars === 0 ? null : Math.max(0.5, Math.floor(stars * 2 + 0.5) / 2);
}

/** Null for none, undefined for one that can't be read. */
function parseDate(value: string): string | null | undefined {
  if (!value) {
    return null;
  }
  const match = /^(\d{4})([/-])(\d{2})\2(\d{2})$/.exec(value);
  return (match && calendarDay(match[1]!, match[3]!, match[4]!)) ?? undefined;
}

type Read = { start: string | null; finish: string | null };

/** The dash of a range can be the same as the dashes in its dates. */
const RANGE = /^([\d/-]{10})?\s*-\s*([\d/-]{10})?$/;

/**
 * Never refuses the row: no range was seen in a real export yet. What can't be
 * read is left out, and Last Date Read still has the day of the last one.
 */
function parseReads(value: string): Read[] {
  return value.split(",").flatMap((text) => {
    const part = text.trim();
    const range = RANGE.exec(part);
    const start = parseDate(range?.[1] ?? "") ?? null;
    const finish = parseDate(range ? (range[2] ?? "") : part) ?? null;
    if (!start && !finish) {
      return [];
    }
    const isReversed = start && finish && start > finish;
    return [{ start: isReversed ? null : start, finish }];
  });
}

const latest = (days: readonly (string | null)[]): string | null =>
  days.reduce((last, day) => (day && day > (last ?? "") ? day : last), null);

/**
 * The one read the import keeps, as of a Goodreads export: the last that was
 * finished, or for a book that is not finished, when it was last begun.
 */
function chooseRead(
  status: string,
  reads: readonly Read[],
  lastRead: string | null
): Read {
  const begun = latest(
    reads.map(({ start, finish }) => (finish ? null : start))
  );
  if (status === "read") {
    const finish = latest(reads.map((read) => read.finish));
    if (finish) {
      const same = reads.filter((read) => read.finish === finish);
      return { start: latest(same.map(({ start }) => start)), finish };
    }
    const isBefore = begun && lastRead && begun <= lastRead;
    return { start: isBefore ? begun : null, finish: lastRead };
  }
  if (status === "currently-reading") {
    return { start: begun, finish: null };
  }
  if (status === "paused" || status === "did-not-finish") {
    // Its end is the day it was put away, not one on which it was read.
    return { start: begun ?? latest(reads.map((r) => r.start)), finish: null };
  }
  return { start: null, finish: null };
}

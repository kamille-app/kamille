/**
 * Goodreads library export (`goodreads_library_export.csv`).
 *
 * The header this accepts is the export Goodreads still offers under
 * My Books → Import and export → Export Library:
 * Book Id, Title, Author, Author l-f, Additional Authors, ISBN, ISBN13,
 * My Rating, Average Rating, Publisher, Binding, Number of Pages,
 * Year Published, Original Publication Year, Date Read, Date Added,
 * Bookshelves, Bookshelves with positions, Exclusive Shelf, My Review,
 * Spoiler, Private Notes, Read Count, Owned Copies.
 * Extra columns are ignored. Only the columns the import reads are required.
 */

export const GOODREADS_CSV_MAX_BYTES = 10 * 1024 * 1024;
export const GOODREADS_CSV_MAX_ROWS = 20_000;
export const GOODREADS_TEXT_MAX = 20_000;
/** As it is in the file, with its tags. Longer ones are not even cleaned. */
export const GOODREADS_RAW_TEXT_MAX = 5 * GOODREADS_TEXT_MAX;
/** An export has 24. */
const MAX_COLUMNS = 200;

export const GOODREADS_COLUMNS = [
  "Book Id",
  "Title",
  "Author",
  "Author l-f",
  "Additional Authors",
  "ISBN",
  "ISBN13",
  "My Rating",
  "Average Rating",
  "Publisher",
  "Binding",
  "Number of Pages",
  "Year Published",
  "Original Publication Year",
  "Date Read",
  "Date Added",
  "Bookshelves",
  "Bookshelves with positions",
  "Exclusive Shelf",
  "My Review",
  "Spoiler",
  "Private Notes",
  "Read Count",
  "Owned Copies",
] as const;

/** Columns the import reads. Anything else in the export may be absent. */
export const GOODREADS_REQUIRED_COLUMNS = [
  "Book Id",
  "Title",
  "Author",
  "ISBN",
  "ISBN13",
  "My Rating",
  "Date Read",
  "Date Added",
  "Exclusive Shelf",
  "My Review",
  "Spoiler",
  "Private Notes",
  "Owned Copies",
] as const;

export class GoodreadsCsvError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "GoodreadsCsvError";
  }
}

/** A row of either export. */
export type ParsedGoodreadsRow = {
  rowNumber: number;
  /** Goodreads's own id. Empty for StoryGraph, which has none. */
  bookId: string;
  title: string;
  author: string;
  isbn10: string | null;
  isbn13: string | null;
  /** 1–5, or null when Goodreads stored 0 / blank. StoryGraph has halves. */
  rating: number | null;
  /** `YYYY-MM-DD`, or null when Date Read is empty. */
  dateRead: string | null;
  /** When that read began. Only of StoryGraph, and only when it is known. */
  dateStarted?: string;
  dateAdded: string | null;
  exclusiveShelf: string;
  review: string | null;
  spoiler: boolean;
  privateNotes: string | null;
  owned: boolean;
  invalidReason: string | null;
};

export const NOT_AN_EXPORT =
  "This file is not a Goodreads or StoryGraph library export.";

export const EXPORT_TOO_LARGE =
  "That file is larger than 10 MB. Export your library again, or split it.";

/** An export as it was read: where each column is, and the rows below. */
export type ExportTable = { columns: Map<string, number>; rows: string[][] };

/** Reads the CSV of either service, before it is known which one it is of. */
export function readExportTable(
  text: string,
  options: { byteLength?: number } = {}
): ExportTable {
  const byteLength = options.byteLength ?? Buffer.byteLength(text);
  if (byteLength > GOODREADS_CSV_MAX_BYTES) {
    throw new GoodreadsCsvError(EXPORT_TOO_LARGE);
  }
  const source = text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
  // One more than fits, to see that there are too many.
  const table = readGoodreadsTable(source, GOODREADS_CSV_MAX_ROWS + 1);
  const header = table[0];
  if (!header || header.every((cell) => cell.trim() === "")) {
    throw new GoodreadsCsvError(NOT_AN_EXPORT);
  }
  return {
    columns: new Map(header.map((cell, index) => [cell.trim(), index])),
    rows: table.slice(1),
  };
}

/** Both services have the same limit. */
export function checkRowCount(rows: readonly string[][]): void {
  if (rows.length > GOODREADS_CSV_MAX_ROWS) {
    throw new GoodreadsCsvError(
      `That export has more than ${GOODREADS_CSV_MAX_ROWS.toLocaleString("en-US")} books.`
    );
  }
}

export function parseGoodreadsCsv(
  text: string,
  options: { byteLength?: number } = {}
): ParsedGoodreadsRow[] {
  return parseGoodreadsTable(readExportTable(text, options));
}

export function parseGoodreadsTable({
  columns,
  rows,
}: ExportTable): ParsedGoodreadsRow[] {
  const missing = GOODREADS_REQUIRED_COLUMNS.filter(
    (name) => !columns.has(name)
  );
  if (missing.length > 0) {
    throw new GoodreadsCsvError(
      `This file is not a Goodreads library export. Missing ${missing.join(", ")}.`
    );
  }
  checkRowCount(rows);
  return rows.map((row, index) => parseRow(row, columns, index + 2));
}

function parseRow(
  row: string[],
  columns: Map<string, number>,
  rowNumber: number
): ParsedGoodreadsRow {
  const cell = (name: (typeof GOODREADS_COLUMNS)[number]) =>
    (row[columns.get(name) ?? -1] ?? "")
      // Postgres refuses a zero character, and with it the whole import.
      .replaceAll("\0", "")
      .trim();
  const bookId = cell("Book Id");
  const title = cell("Title");
  const author = cell("Author");
  const shelf = cell("Exclusive Shelf");
  const rating = parseRating(cell("My Rating"));
  const dateRead = parseGoodreadsDate(cell("Date Read"));
  const dateAdded = parseGoodreadsDate(cell("Date Added"));
  const rawReview = cell("My Review");
  const rawNotes = cell("Private Notes");
  const reviewFits = rawReview.length <= GOODREADS_RAW_TEXT_MAX;
  const notesFit = rawNotes.length <= GOODREADS_RAW_TEXT_MAX;
  const review = reviewFits ? goodreadsRichText(rawReview) : null;
  const notes = notesFit ? goodreadsRichText(rawNotes) : null;
  const owned = parseOwned(cell("Owned Copies"));
  const isbn10 = normalizeExportIsbn(cell("ISBN"), 10);
  const isbn13 = normalizeExportIsbn(cell("ISBN13"), 13);
  let invalidReason: string | null = null;
  if (!/^\d{1,20}$/.test(bookId)) {
    invalidReason = "Book Id is missing";
  } else if (!title) {
    invalidReason = "Title is missing";
  } else if (!shelf) {
    invalidReason = "Exclusive shelf is missing";
  } else if (rating.invalid) {
    invalidReason = "My Rating is not a number from 0 to 5";
  } else if (dateRead.invalid) {
    invalidReason = "Date Read is not a YYYY/MM/DD date";
  } else if (dateAdded.invalid) {
    invalidReason = "Date Added is not a YYYY/MM/DD date";
  } else if (owned.invalid) {
    invalidReason = "Owned Copies is not a number";
  } else if (!reviewFits || (review?.length ?? 0) > GOODREADS_TEXT_MAX) {
    invalidReason = "My Review is longer than 20,000 characters";
  } else if (!notesFit || (notes?.length ?? 0) > GOODREADS_TEXT_MAX) {
    invalidReason = "Private Notes are longer than 20,000 characters";
  }
  return {
    rowNumber,
    bookId,
    title,
    author,
    isbn10,
    isbn13,
    rating: rating.value,
    dateRead: dateRead.value,
    dateAdded: dateAdded.value,
    exclusiveShelf: shelf,
    review,
    spoiler: /^(true|yes|1)$/i.test(cell("Spoiler")),
    privateNotes: notes,
    owned: owned.value,
    invalidReason,
  };
}

/**
 * The tags that format a Goodreads review. Only these are markup: anything
 * else between `<` and `>`, such as "A < B and C > D" or "<Smith>", is what
 * the person wrote.
 *
 * A tag ends before the next `<`, so each part of the text is read once,
 * however many `<` have no `>`.
 */
const TAG =
  /<(\/?)(a|b|blockquote|br|center|cite|code|del|div|em|font|h[1-6]|hr|i|img|li|ol|p|pre|s|small|span|spoiler|strike|strong|sub|sup|table|tbody|td|th|thead|tr|tt|u|ul)(\/|\s[^<>]*)?>(\s*)/gi;

/** Nothing, `/`, or `name=`. In "a <b && c> d" there is something else. */
const TAG_REST = /^\s*(?:$|\/|[a-z][\w:-]*\s*=)/i;

const MARKDOWN: Record<string, string> = {
  i: "*",
  em: "*",
  b: "**",
  strong: "**",
};

const ENTITIES: Record<string, string> = {
  amp: "&",
  lt: "<",
  gt: ">",
  quot: '"',
  apos: "'",
  "#39": "'",
};

/** Leaves out `<!-- … -->`. A comment that does not end stays: it is text. */
function withoutComments(text: string): string {
  let kept = "";
  let from = 0;
  for (;;) {
    const start = text.indexOf("<!--", from);
    // HTML ends `<!-->` there too, so its own dashes count.
    const end = start < 0 ? -1 : text.indexOf("-->", start + 2);
    if (end < 0) {
      return kept + text.slice(from);
    }
    kept += text.slice(from, start);
    from = end + 3;
  }
}

/**
 * `<br>` becomes a newline, `</p>` a blank line, italics and bold become
 * markdown, and other formatting tags drop. The result is plain text: it can
 * hold `<` and `>`, so nothing may show it as HTML.
 */
export function goodreadsRichText(value: string): string | null {
  if (!value) {
    return null;
  }
  const text = withoutComments(value)
    .replace(/&nbsp;/gi, " ")
    .replace(TAG, (tag, slash: string, name: string, rest = "", space = "") => {
      if (!TAG_REST.test(rest)) {
        return tag;
      }
      const kind = name.toLowerCase();
      if (kind === "p" && slash) {
        return "\n\n";
      }
      const by = kind === "br" && !slash ? "\n" : (MARKDOWN[kind] ?? "");
      return by + space;
    })
    // After the tags, so that an escaped `&lt;b&gt;` stays text, and in one
    // pass, so that `&amp;lt;` becomes `&lt;`.
    .replace(
      /&(amp|lt|gt|quot|apos|#39);/gi,
      (entity, name: string) => ENTITIES[name.toLowerCase()] ?? entity
    )
    .replace(/\n{3,}/g, "\n\n")
    .trim();
  return text.length > 0 ? text : null;
}

function parseRating(value: string): {
  value: number | null;
  invalid: boolean;
} {
  if (!value || value === "0") {
    return { value: null, invalid: false };
  }
  const match = /^([0-5])(?:\.0+)?$/.exec(value);
  if (!match) {
    return { value: null, invalid: true };
  }
  const rating = Number(match[1]);
  return { value: rating === 0 ? null : rating, invalid: false };
}

function parseGoodreadsDate(value: string): {
  value: string | null;
  invalid: boolean;
} {
  if (!value) {
    return { value: null, invalid: false };
  }
  const match = /^(\d{4})\/(\d{2})\/(\d{2})$/.exec(value);
  const day = match && calendarDay(match[1]!, match[2]!, match[3]!);
  return day ? { value: day, invalid: false } : { value: null, invalid: true };
}

/** `YYYY-MM-DD`, or null when the calendar has no such day. */
export function calendarDay(
  yyyy: string,
  mm: string,
  dd: string
): string | null {
  const year = Number(yyyy);
  const month = Number(mm);
  const day = Number(dd);
  const utc = new Date(Date.UTC(year, month - 1, day));
  if (
    utc.getUTCFullYear() !== year ||
    utc.getUTCMonth() !== month - 1 ||
    utc.getUTCDate() !== day
  ) {
    return null;
  }
  return `${yyyy}-${mm}-${dd}`;
}

function parseOwned(value: string): { value: boolean; invalid: boolean } {
  if (!value) {
    return { value: false, invalid: false };
  }
  if (!/^\d+$/.test(value)) {
    return { value: false, invalid: true };
  }
  return { value: Number(value) > 0, invalid: false };
}

/** Excel wraps export ISBNs as `="0441478123"` and blanks as `=""`. */
export function unwrapGoodreadsIsbn(value: string): string {
  const match = /^="([\s\S]*)"$/.exec(value.trim());
  return (match ? match[1] : value).trim();
}

export function normalizeExportIsbn(
  value: string,
  length: 10 | 13
): string | null {
  const compact = unwrapGoodreadsIsbn(value)
    .replace(/[\s-]/g, "")
    .toUpperCase();
  if (!compact) {
    return null;
  }
  if (length === 13 && /^\d{13}$/.test(compact)) {
    return compact;
  }
  if (length === 10 && /^\d{9}[\dX]$/.test(compact)) {
    return compact;
  }
  return null;
}

/**
 * RFC 4180, plus the unquoted `="isbn"` cells Goodreads writes.
 * A quote opens a quoted field only at the start of a cell.
 *
 * Stops after `maxRows` rows below the header. Empty ones are left out and do
 * not count, so a file of blank lines takes no memory.
 */
export function readGoodreadsTable(text: string, maxRows: number): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let at = 0;
  const endCell = (field: string) => {
    if (row.length >= MAX_COLUMNS) {
      throw new GoodreadsCsvError(NOT_AN_EXPORT);
    }
    row.push(field);
  };
  const endRow = (field: string) => {
    endCell(field);
    if (rows.length === 0 || row.some((cell) => cell !== "")) {
      rows.push(row);
    }
    row = [];
  };
  while (at < text.length) {
    const [field, end] =
      text[at] === '"' ? quotedField(text, at) : plainField(text, at);
    at = end;
    if (at >= text.length) {
      if (field !== "" || row.length > 0) {
        endRow(field);
      }
      return rows;
    }
    if (text[at] === ",") {
      endCell(field);
      at += 1;
      continue;
    }
    at += text[at] === "\r" && text[at + 1] === "\n" ? 2 : 1;
    endRow(field);
    if (rows.length > maxRows) {
      return rows;
    }
  }
  // The text ended after a comma: the last cell is empty, not missing.
  if (row.length > 0) {
    endRow("");
  }
  return rows;
}

const END_OF_FIELD = /[,\r\n]/g;

/** Up to the next comma or line end. Goodreads writes `="0441478123"`. */
function plainField(text: string, start: number): [string, number] {
  END_OF_FIELD.lastIndex = start;
  const end = END_OF_FIELD.exec(text)?.index ?? text.length;
  return [text.slice(start, end), end];
}

/** Cut out in one piece: a field can be as long as the file. */
function quotedField(text: string, start: number): [string, number] {
  let close = text.indexOf('"', start + 1);
  while (close !== -1 && text[close + 1] === '"') {
    close = text.indexOf('"', close + 2);
  }
  const end = close + 1;
  if (close === -1 || (end < text.length && !",\r\n".includes(text[end]!))) {
    throw new GoodreadsCsvError(NOT_AN_EXPORT);
  }
  return [text.slice(start + 1, close).replaceAll('""', '"'), end];
}

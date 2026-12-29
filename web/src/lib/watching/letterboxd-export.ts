import { listZip, type ZipEntry, ZipError } from "@/lib/files/read-zip.server";
import { cutText } from "@/lib/text/cut";
import {
  LETTERBOXD_TOO_LARGE,
  LETTERBOXD_ZIP_MAX_BYTES,
} from "@/lib/watching/letterboxd-file";
import type {
  LetterboxdExportCounts,
  LetterboxdFilmDraft,
  LetterboxdLogDraft,
} from "@/lib/watching/letterboxd-plan";

export const LETTERBOXD_MAX_ENTRIES = 500;
export const LETTERBOXD_FILE_MAX_BYTES = 8 * 1024 * 1024;
export const LETTERBOXD_TOTAL_MAX_BYTES = 32 * 1024 * 1024;
export const LETTERBOXD_MAX_FILMS = 20_000;
/** Of one file in the zip. A film can be in the diary many times. */
export const LETTERBOXD_MAX_ROWS = 100_000;
/** An export has at most 9. */
const MAX_COLUMNS = 200;
export const LETTERBOXD_TEXT_MAX = 20_000;

export const NOT_A_LETTERBOXD_EXPORT = "This zip is not a Letterboxd export.";

const KNOWN_FILES = [
  "diary.csv",
  "reviews.csv",
  "watched.csv",
  "ratings.csv",
  "watchlist.csv",
  "likes/films.csv",
  "profile.csv",
] as const;

const KNOWN = new Set<string>(KNOWN_FILES);

const DIARY_COLUMNS = [
  "Date",
  "Name",
  "Year",
  "Letterboxd URI",
  "Rating",
  "Rewatch",
  "Tags",
  "Watched Date",
] as const;

const REVIEW_COLUMNS = [
  "Date",
  "Name",
  "Year",
  "Letterboxd URI",
  "Rating",
  "Rewatch",
  "Review",
  "Tags",
  "Watched Date",
] as const;

const FILM_COLUMNS = ["Date", "Name", "Year", "Letterboxd URI"] as const;

const RATING_COLUMNS = [
  "Date",
  "Name",
  "Year",
  "Letterboxd URI",
  "Rating",
] as const;

export class LetterboxdExportError extends Error {
  constructor(message: string) {
    super(message);
    this.name = "LetterboxdExportError";
  }
}

export type ParsedLetterboxdExport = {
  films: LetterboxdFilmDraft[];
  counts: LetterboxdExportCounts;
};

type FilmRow = {
  name: string;
  year: number | null;
  uri: string;
  rating: number | null;
  rewatch: boolean;
  tags: string[];
  watchedOn: string | null;
  review: string | null;
};

type FilmBuild = {
  key: string;
  name: string;
  year: number | null;
  filmUri: string | null;
  logs: LetterboxdLogDraft[];
  inWatched: boolean;
  hasDiary: boolean;
  shelfRating: number | null;
  liked: boolean;
  watchlist: boolean;
  favouritePosition: number | null;
};

export function letterboxdFilmKey(name: string, year: number | null): string {
  return `${name}\u001f${year ?? ""}`;
}

/** Half stars become 1–10. Blank is unset. Anything else is invalid. */
export function letterboxdRating(value: string): {
  rating: number | null;
  invalid: boolean;
} {
  const trimmed = value.trim();
  if (!trimmed) {
    return { rating: null, invalid: false };
  }
  if (!/^(?:[1-4](?:\.0|\.5)?|0\.5|5(?:\.0)?)$/.test(trimmed)) {
    return { rating: null, invalid: true };
  }
  return { rating: Math.round(Number(trimmed) * 2), invalid: false };
}

export function parseLetterboxdZip(bytes: Uint8Array): ParsedLetterboxdExport {
  if (bytes.byteLength > LETTERBOXD_ZIP_MAX_BYTES) {
    throw new LetterboxdExportError(LETTERBOXD_TOO_LARGE);
  }
  if (!looksLikeZip(bytes)) {
    throw new LetterboxdExportError("That file is not a zip.");
  }
  let entries: ZipEntry[];
  try {
    entries = inspectZip(bytes);
  } catch (error) {
    if (error instanceof LetterboxdExportError) {
      throw error;
    }
    throw unreadable(error, "That file is not a zip.");
  }
  const files = entries.filter(
    ({ name }) => name.length > 0 && !name.endsWith("/") && !isFromMac(name)
  );
  const prefix = rootPrefix(files.map(({ name }) => name));
  const wanted = new Map<string, ZipEntry>();
  let ignoredFiles = 0;
  for (const entry of files) {
    const { name } = entry;
    const relative =
      prefix && name.startsWith(prefix) ? name.slice(prefix.length) : name;
    if (relative.endsWith("/")) {
      continue;
    }
    if (!KNOWN.has(relative)) {
      ignoredFiles += 1;
      continue;
    }
    if (wanted.has(relative)) {
      throw new LetterboxdExportError(NOT_A_LETTERBOXD_EXPORT);
    }
    wanted.set(relative, entry);
  }
  if (wanted.size === 0) {
    throw new LetterboxdExportError(NOT_A_LETTERBOXD_EXPORT);
  }
  const text = new Map<string, string>();
  for (const [relative, entry] of wanted) {
    text.set(relative, decodeCsv(unpackEntry(entry)));
  }
  return assembleExport(text, ignoredFiles);
}

function looksLikeZip(bytes: Uint8Array): boolean {
  if (bytes.byteLength < 4) {
    return false;
  }
  return (
    bytes[0] === 0x50 &&
    bytes[1] === 0x4b &&
    (bytes[2] === 0x03 || bytes[2] === 0x05 || bytes[2] === 0x07) &&
    (bytes[3] === 0x04 || bytes[3] === 0x06 || bytes[3] === 0x08)
  );
}

/** Its files, when together they are small enough to unpack. */
function inspectZip(bytes: Uint8Array): ZipEntry[] {
  const entries = listZip(bytes, {
    maxEntries: LETTERBOXD_MAX_ENTRIES,
    tooMany: () => new LetterboxdExportError("That zip has too many files."),
  });
  let total = 0;
  for (const { name, size } of entries) {
    assertSafeName(name);
    if (size > LETTERBOXD_FILE_MAX_BYTES) {
      throw new LetterboxdExportError(
        "That zip contains a file that is too large."
      );
    }
    total += size;
    if (total > LETTERBOXD_TOTAL_MAX_BYTES) {
      throw new LetterboxdExportError(
        "That zip is larger than 32 MB uncompressed."
      );
    }
  }
  return entries;
}

function unpackEntry(entry: ZipEntry): Uint8Array {
  try {
    return entry.unpack();
  } catch (error) {
    throw unreadable(error, "That zip is damaged.");
  }
}

/** What a person can do about it, or else what it looks like. */
function unreadable(error: unknown, otherwise: string): LetterboxdExportError {
  const reason = error instanceof ZipError ? error.reason : "damaged";
  return new LetterboxdExportError(
    reason === "encrypted"
      ? "That zip has a password. Choose the zip as Letterboxd sent it, or make one without a password."
      : reason === "zip64"
        ? "Kamille can't read this kind of zip. Choose the zip as Letterboxd sent it, or zip the folder again on your computer."
        : otherwise
  );
}

/** What a Mac adds to a folder that is zipped again there. */
const isFromMac = (name: string) =>
  name.startsWith("__MACOSX/") || /(^|\/)\.DS_Store$/.test(name);

function assertSafeName(name: string): void {
  if (
    name.startsWith("/") ||
    name.includes("\\") ||
    name.split("/").includes("..")
  ) {
    throw new LetterboxdExportError("That zip contains an unsafe file name.");
  }
}

function rootPrefix(names: readonly string[]): string {
  if (names.length === 0 || names.some((name) => !name.includes("/"))) {
    return "";
  }
  const top = names[0]?.split("/")[0] ?? "";
  if (
    !top ||
    top === "likes" ||
    top === "lists" ||
    top === "deleted" ||
    top === "orphaned"
  ) {
    return "";
  }
  const prefix = `${top}/`;
  return names.every((name) => name.startsWith(prefix)) ? prefix : "";
}

function decodeCsv(bytes: Uint8Array): string {
  const text = new TextDecoder("utf-8", { fatal: false }).decode(bytes);
  return text.charCodeAt(0) === 0xfeff ? text.slice(1) : text;
}

function assembleExport(
  files: ReadonlyMap<string, string>,
  ignoredFiles: number
): ParsedLetterboxdExport {
  const films = new Map<string, FilmBuild>();
  const uriIndex = new Map<string, { name: string; year: number | null }>();
  const logByUri = new Map<string, LetterboxdLogDraft>();
  const diaryByWatch = new Map<string, WatchGroup>();
  const counts: LetterboxdExportCounts = {
    watches: 0,
    watchedWithoutDate: 0,
    ratings: 0,
    reviews: 0,
    unusedReviews: 0,
    likes: 0,
    watchlist: 0,
    favourites: 0,
    ignoredFiles,
    unreadableRows: 0,
    truncatedReviews: 0,
  };
  const watchedKeys = new Set<string>();
  const diaryKeys = new Set<string>();

  const diary = readTable(files.get("diary.csv"), DIARY_COLUMNS, "diary.csv");
  for (const row of diary.rows) {
    const parsed = takeDiary(row, diary.columns, counts);
    if (!parsed) {
      continue;
    }
    counts.watches += 1;
    const film = ensureFilm(films, parsed, false);
    diaryKeys.add(film.key);
    film.hasDiary = true;
    rememberUri(uriIndex, parsed);
    const log: LetterboxdLogDraft = {
      externalId: parsed.uri,
      watchedOn: parsed.watchedOn,
      rating: parsed.rating,
      rewatch: parsed.rewatch,
      tags: parsed.tags,
      review: null,
      source: "diary",
    };
    film.logs.push(log);
    // The import stores one log for a URI, so a row that repeats one is no
    // place for a review.
    if (!logByUri.has(parsed.uri)) {
      logByUri.set(parsed.uri, log);
      pushGroup(diaryByWatch, watchKey(parsed), log);
    }
  }

  const reviews = readTable(
    files.get("reviews.csv"),
    REVIEW_COLUMNS,
    "reviews.csv"
  );
  // A film can be logged more than once on a day. First every review goes to
  // the log with its own URI. Then the others, in the order of reviews.csv,
  // each take the next log of that film and day, in the order of diary.csv,
  // that has no review yet.
  const reviewed = new Set<LetterboxdLogDraft>();
  const unplaced: FilmRow[] = [];
  for (const row of reviews.rows) {
    const parsed = takeDiary(row, reviews.columns, counts);
    if (!parsed) {
      continue;
    }
    const log = logByUri.get(parsed.uri);
    if (log && addReview(log, parsed, counts)) {
      reviewed.add(log);
    } else {
      unplaced.push(parsed);
    }
  }
  for (const parsed of unplaced) {
    const log =
      nextWithoutReview(diaryByWatch.get(watchKey(parsed)), reviewed) ??
      logByUri.get(parsed.uri);
    if (log) {
      if (addReview(log, parsed, counts)) {
        reviewed.add(log);
      } else {
        // A second text for a URI that has one. The import would leave out a
        // second log for that URI, so say here that the row was not used.
        counts.unusedReviews += 1;
      }
      continue;
    }
    counts.reviews += 1;
    const film = ensureFilm(films, parsed, false);
    rememberUri(uriIndex, parsed);
    const alone: LetterboxdLogDraft = {
      externalId: parsed.uri,
      watchedOn: null,
      rating: parsed.rating,
      rewatch: parsed.rewatch,
      tags: parsed.tags,
      review: parsed.review,
      source: "review",
    };
    film.logs.push(alone);
    logByUri.set(parsed.uri, alone);
  }

  absorbFilms(
    files.get("watched.csv"),
    FILM_COLUMNS,
    "watched.csv",
    films,
    uriIndex,
    (film) => {
      film.inWatched = true;
      watchedKeys.add(film.key);
    },
    counts
  );
  const ratings = readTable(
    files.get("ratings.csv"),
    RATING_COLUMNS,
    "ratings.csv"
  );
  for (const row of ratings.rows) {
    const parsed = takeDiary(row, ratings.columns, counts);
    if (!parsed || parsed.rating == null) {
      continue;
    }
    counts.ratings += 1;
    const film = ensureFilm(films, parsed, true);
    rememberUri(uriIndex, parsed);
    film.shelfRating = parsed.rating;
  }
  absorbFilms(
    files.get("likes/films.csv"),
    FILM_COLUMNS,
    "likes/films.csv",
    films,
    uriIndex,
    (film) => {
      film.liked = true;
      counts.likes += 1;
    },
    counts
  );
  absorbFilms(
    files.get("watchlist.csv"),
    FILM_COLUMNS,
    "watchlist.csv",
    films,
    uriIndex,
    (film) => {
      film.watchlist = true;
      counts.watchlist += 1;
    },
    counts
  );

  const profile = files.get("profile.csv");
  if (profile != null) {
    const table = readLetterboxdTable(profile);
    const header = table[0];
    if (!header) {
      throw new LetterboxdExportError(
        `${NOT_A_LETTERBOXD_EXPORT} profile.csv is missing Favorite Films.`
      );
    }
    const columns = new Map(header.map((cell, index) => [cell.trim(), index]));
    if (!columns.has("Favorite Films")) {
      throw new LetterboxdExportError(
        `${NOT_A_LETTERBOXD_EXPORT} profile.csv is missing Favorite Films.`
      );
    }
    const favouriteCell = (
      table[1]?.[columns.get("Favorite Films") ?? -1] ?? ""
    ).trim();
    const urls = favouriteCell.match(/https?:\/\/[^\s,]+/g) ?? [];
    let position = 0;
    for (const url of urls) {
      if (position >= 4) {
        break;
      }
      const found = uriIndex.get(url);
      if (!found) {
        continue;
      }
      position += 1;
      const film = ensureFilm(films, { ...found, uri: url }, true);
      if (film.favouritePosition == null) {
        film.favouritePosition = position;
        counts.favourites += 1;
      }
    }
  }

  for (const key of watchedKeys) {
    if (!diaryKeys.has(key)) {
      counts.watchedWithoutDate += 1;
    }
  }
  return {
    films: [...films.values()].map(finishFilm),
    counts,
  };
}

function finishFilm(film: FilmBuild): LetterboxdFilmDraft {
  return {
    key: film.key,
    name: film.name,
    year: film.year,
    filmUri: film.filmUri,
    logs: film.logs,
    watchedOnly: film.inWatched && !film.hasDiary,
    shelfRating: film.shelfRating,
    liked: film.liked,
    watchlist: film.watchlist,
    favouritePosition: film.favouritePosition,
  };
}

function absorbFilms(
  text: string | undefined,
  required: readonly string[],
  fileName: string,
  films: Map<string, FilmBuild>,
  uriIndex: Map<string, { name: string; year: number | null }>,
  apply: (film: FilmBuild) => void,
  counts: LetterboxdExportCounts
): void {
  const table = readTable(text, required, fileName);
  for (const row of table.rows) {
    const parsed = takeDiary(row, table.columns, counts);
    if (!parsed) {
      continue;
    }
    const film = ensureFilm(films, parsed, true);
    rememberUri(uriIndex, parsed);
    apply(film);
  }
}

function ensureFilm(
  films: Map<string, FilmBuild>,
  row: { name: string; year: number | null; uri?: string },
  filmLink: boolean
): FilmBuild {
  const key = letterboxdFilmKey(row.name, row.year);
  const existing = films.get(key);
  if (existing) {
    if (filmLink && row.uri && !existing.filmUri) {
      existing.filmUri = row.uri;
    }
    return existing;
  }
  if (films.size >= LETTERBOXD_MAX_FILMS) {
    throw new LetterboxdExportError(
      `That export has more than ${LETTERBOXD_MAX_FILMS.toLocaleString("en-US")} films.`
    );
  }
  const created: FilmBuild = {
    key,
    name: row.name,
    year: row.year,
    filmUri: filmLink ? (row.uri ?? null) : null,
    logs: [],
    inWatched: false,
    hasDiary: false,
    shelfRating: null,
    liked: false,
    watchlist: false,
    favouritePosition: null,
  };
  films.set(key, created);
  return created;
}

function rememberUri(
  index: Map<string, { name: string; year: number | null }>,
  row: { name: string; year: number | null; uri: string }
): void {
  if (!row.uri || index.has(row.uri)) {
    return;
  }
  index.set(row.uri, { name: row.name, year: row.year });
}

function watchKey(row: FilmRow): string {
  return `${letterboxdFilmKey(row.name, row.year)}\u001f${row.watchedOn ?? ""}`;
}

/** The diary's logs of one film on one day. Those before `next` are taken. */
type WatchGroup = { logs: LetterboxdLogDraft[]; next: number };

function pushGroup(
  groups: Map<string, WatchGroup>,
  key: string,
  log: LetterboxdLogDraft
): void {
  const group = groups.get(key);
  if (group) {
    group.logs.push(log);
    return;
  }
  groups.set(key, { logs: [log], next: 0 });
}

/** Never looks at a log twice, so all reviews of a day take one pass. */
function nextWithoutReview(
  group: WatchGroup | undefined,
  reviewed: ReadonlySet<LetterboxdLogDraft>
): LetterboxdLogDraft | null {
  while (group && group.next < group.logs.length) {
    const log = group.logs[group.next];
    group.next += 1;
    if (log && !reviewed.has(log)) {
      return log;
    }
  }
  return null;
}

/**
 * Fills what is empty on the log, and counts the review if that adds
 * something. False, and nothing is changed, when that would replace the text
 * of another review.
 */
function addReview(
  log: LetterboxdLogDraft,
  row: FilmRow,
  counts: LetterboxdExportCounts
): boolean {
  if (log.review && row.review && log.review !== row.review) {
    return false;
  }
  const { review, rating, tags } = log;
  log.review ??= row.review;
  log.rating ??= row.rating;
  if (log.tags.length === 0 && row.tags.length > 0) {
    log.tags = row.tags;
  }
  if (log.review !== review || log.rating !== rating || log.tags !== tags) {
    counts.reviews += 1;
  }
  return true;
}

function readTable(
  text: string | undefined,
  required: readonly string[],
  fileName: string
): { columns: Map<string, number>; rows: string[][] } {
  if (text == null) {
    return { columns: new Map(), rows: [] };
  }
  const table = readLetterboxdTable(text);
  const header = table[0];
  if (!header || header.every((value) => value.trim() === "")) {
    throw new LetterboxdExportError(
      `${NOT_A_LETTERBOXD_EXPORT} ${fileName} is missing ${required.join(", ")}.`
    );
  }
  const columns = new Map(header.map((value, index) => [value.trim(), index]));
  const missing = required.filter((name) => !columns.has(name));
  if (missing.length > 0) {
    throw new LetterboxdExportError(
      `${NOT_A_LETTERBOXD_EXPORT} ${fileName} is missing ${missing.join(", ")}.`
    );
  }
  return {
    columns,
    rows: table.slice(1),
  };
}

function takeDiary(
  row: string[],
  columns: Map<string, number>,
  counts: LetterboxdExportCounts
): FilmRow | null {
  const parsed = parseDiary(row, columns);
  if (parsed.unreadable) {
    counts.unreadableRows += 1;
    return null;
  }
  if (parsed.truncated) {
    counts.truncatedReviews += 1;
  }
  return parsed.row;
}

function parseDiary(
  row: string[],
  columns: Map<string, number>
): { row: FilmRow | null; unreadable: boolean; truncated: boolean } {
  const name = cell(row, columns, "Name");
  const uri = cell(row, columns, "Letterboxd URI");
  if (!name || name.length > 500 || !uri || uri.length > 500) {
    return { row: null, unreadable: true, truncated: false };
  }
  const rating = letterboxdRating(cell(row, columns, "Rating"));
  const watched = calendarDate(cell(row, columns, "Watched Date"));
  if (rating.invalid || watched.invalid) {
    return { row: null, unreadable: true, truncated: false };
  }
  const rawReview = columns.has("Review")
    ? cell(row, columns, "Review").trim()
    : "";
  const truncated = rawReview.length > LETTERBOXD_TEXT_MAX;
  const review = cutText(rawReview, LETTERBOXD_TEXT_MAX);
  return {
    unreadable: false,
    truncated,
    row: {
      name,
      year: filmYear(cell(row, columns, "Year")),
      uri,
      rating: rating.rating,
      rewatch: cell(row, columns, "Rewatch").trim().toLowerCase() === "yes",
      tags: tagsOf(cell(row, columns, "Tags")),
      watchedOn: watched.value,
      review: review || null,
    },
  };
}

function cell(
  row: string[],
  columns: Map<string, number>,
  name: string
): string {
  return (
    (row[columns.get(name) ?? -1] ?? "")
      // Postgres refuses a zero character, and with it the whole import.
      .replaceAll("\0", "")
      .trim()
  );
}

function filmYear(value: string): number | null {
  if (!/^\d{4}$/.test(value)) {
    return null;
  }
  const year = Number(value);
  if (year < 1 || year > 3000) {
    return null;
  }
  return year;
}

function calendarDate(value: string): {
  value: string | null;
  invalid: boolean;
} {
  if (!value) {
    return { value: null, invalid: false };
  }
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!match) {
    return { value: null, invalid: true };
  }
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  const utc = new Date(Date.UTC(year, month - 1, day));
  if (
    utc.getUTCFullYear() !== year ||
    utc.getUTCMonth() !== month - 1 ||
    utc.getUTCDate() !== day
  ) {
    return { value: null, invalid: true };
  }
  return { value: `${match[1]}-${match[2]}-${match[3]}`, invalid: false };
}

function tagsOf(value: string): string[] {
  if (!value) {
    return [];
  }
  const tags: string[] = [];
  // Twenty of forty characters fit well within this.
  const kept = cutText(value, LETTERBOXD_TEXT_MAX);
  const parts = kept.split(",");
  if (kept.length < value.length && value[kept.length] !== ",") {
    // The last one was cut in the middle, and half a tag is another tag.
    parts.pop();
  }
  for (const part of parts) {
    const tag = part.trim();
    if (!tag || tag.length > 40 || tags.length >= 20 || tags.includes(tag)) {
      continue;
    }
    tags.push(tag);
  }
  return tags;
}

/**
 * RFC 4180. A quote opens a field only at the start of a cell.
 * Quoted fields may contain newlines and doubled quotes.
 *
 * Empty rows are left out, so a file of blank lines takes no memory, and
 * too many rows are refused as soon as they are read.
 */
export function readLetterboxdTable(
  text: string,
  maxRows = LETTERBOXD_MAX_ROWS
): string[][] {
  const rows: string[][] = [];
  let row: string[] = [];
  let i = 0;
  const length = text.length;
  const finishCell = (field: string) => {
    if (row.length >= MAX_COLUMNS) {
      throw new LetterboxdExportError(NOT_A_LETTERBOXD_EXPORT);
    }
    row.push(field);
  };
  const finishRow = (field: string) => {
    finishCell(field);
    if (rows.length === 0 || row.some((value) => value !== "")) {
      rows.push(row);
    }
    row = [];
    if (rows.length > maxRows + 1) {
      throw new LetterboxdExportError(
        `That export has more than ${maxRows.toLocaleString("en-US")} rows in one file.`
      );
    }
  };
  while (i < length) {
    if (text[i] === '"') {
      i += 1;
      const parts: string[] = [];
      let partStart = i;
      let closedQuote = false;
      while (i < length) {
        if (text[i] === '"') {
          parts.push(text.slice(partStart, i));
          if (text[i + 1] === '"') {
            parts.push('"');
            i += 2;
            partStart = i;
            continue;
          }
          i += 1;
          closedQuote = true;
          break;
        }
        i += 1;
      }
      if (!closedQuote) {
        throw new LetterboxdExportError(NOT_A_LETTERBOXD_EXPORT);
      }
      const field = parts.length === 1 ? (parts[0] ?? "") : parts.join("");
      if (
        i < length &&
        text[i] !== "," &&
        text[i] !== "\n" &&
        text[i] !== "\r"
      ) {
        throw new LetterboxdExportError(NOT_A_LETTERBOXD_EXPORT);
      }
      if (text[i] === ",") {
        finishCell(field);
        i += 1;
        continue;
      }
      if (text[i] === "\r" && text[i + 1] === "\n") {
        i += 1;
      }
      if (i < length && (text[i] === "\n" || text[i] === "\r")) {
        i += 1;
      }
      finishRow(field);
      continue;
    }
    const start = i;
    while (
      i < length &&
      text[i] !== "," &&
      text[i] !== "\n" &&
      text[i] !== "\r" &&
      text[i] !== '"'
    ) {
      i += 1;
    }
    if (text[i] === '"') {
      throw new LetterboxdExportError(NOT_A_LETTERBOXD_EXPORT);
    }
    const field = text.slice(start, i);
    if (text[i] === ",") {
      finishCell(field);
      i += 1;
      continue;
    }
    if (text[i] === "\r" && text[i + 1] === "\n") {
      i += 1;
    }
    if (i < length && (text[i] === "\n" || text[i] === "\r")) {
      i += 1;
    }
    finishRow(field);
  }
  // The text ended after a comma: the last cell is empty, not missing.
  if (row.length > 0) {
    finishRow("");
  }
  return rows;
}

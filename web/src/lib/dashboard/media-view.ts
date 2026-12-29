import { format } from "date-fns";
import { formatAppChartDay } from "@/lib/datetime";

export type MediaPlay = {
  id: string;
  name: string;
  artists: string;
  imageUrl: string | null;
  /** Spotify page built from the stored item id. Null when it was not stored. */
  url: string | null;
  playedAt: string;
};

export type MediaArtist = {
  id: string;
  name: string;
  imageUrl: string | null;
  genre: string | null;
  /** Spotify page built from the stored item id. Null when it was not stored. */
  url: string | null;
};

export type MediaTrack = {
  id: string;
  name: string;
  artists: string;
  imageUrl: string | null;
  /** Spotify page built from the stored item id. Null when it was not stored. */
  url: string | null;
};

export type MusicHalf = {
  recent: MediaPlay[];
  topArtists: MediaArtist[];
  topTracks: MediaTrack[];
};

export type MediaReading = {
  id: string;
  title: string;
  authors: string;
  coverUrl: string | null;
  pageCount: number | null;
  progressPages: number | null;
  progressPercent: number | null;
};

export type MediaFinished = {
  id: string;
  title: string;
  authors: string;
  coverUrl: string | null;
  finishedOn: string | null;
  /** Hardcover `finished_at_precision`: 1 day, 2 month, 3 year. */
  finishPrecision: number | null;
  rating: number | null;
};

export type BooksHalf = {
  reading: MediaReading[];
  finished: MediaFinished[];
};

/** One logged watch of a film, newest first. Rating is already in half-step stars. */
export type WatchedFilm = {
  /** Watch log id, so two watches of one film stay distinct rows. */
  id: string;
  /** Shelf entry the Movies page selects. */
  entryId: string;
  title: string;
  year: number | null;
  director: string | null;
  posterUrl: string | null;
  watchedOn: string | null;
  rewatch: boolean;
  liked: boolean;
  rating: number | null;
};

/** One show on the Watching shelf. Caption and percent come from the Movies page. */
export type WatchingShow = {
  id: string;
  title: string;
  posterUrl: string | null;
  caption: string | null;
  percent: number;
};

export type WatchingHalf = {
  films: WatchedFilm[];
  shows: WatchingShow[];
};

export type DashboardMedia = {
  syncedAt: string | null;
  /** A connected Hardcover account. Books can also come from a Kamille-only shelf. */
  hardcover: boolean;
  music: MusicHalf | null;
  books: BooksHalf | null;
  watching: WatchingHalf | null;
};

export type MediaLayout = "single" | "split" | "triple";

export type ProgressView =
  | { kind: "pages"; current: number; total: number; percent: number }
  | { kind: "percent"; percent: number }
  | { kind: "none" };

export type StarState = "full" | "half" | "empty";

const MINUTE_MS = 60_000;
const HOUR_MS = 60 * MINUTE_MS;
const DAY_MS = 24 * HOUR_MS;

export function mediaLayout(
  data: Pick<DashboardMedia, "music" | "books" | "watching">
): MediaLayout | null {
  const count =
    Number(Boolean(data.music)) +
    Number(Boolean(data.books)) +
    Number(Boolean(data.watching));
  if (count >= 3) return "triple";
  if (count === 2) return "split";
  if (count === 1) return "single";
  return null;
}

export function mediaHeading(
  data: Pick<DashboardMedia, "music" | "books" | "watching">
): string | null {
  const layout = mediaLayout(data);
  if (layout === "triple" || layout === "split") return "Recent media";
  if (data.music) return "Recent music";
  if (data.books) return "Recent reading";
  if (data.watching) return "Recent watching";
  return null;
}

/** Year and director on one line, the same shape as a film row on Movies. */
export function filmSubtitle(
  year: number | null,
  director: string | null
): string {
  const name = director?.trim() ? director.trim() : null;
  if (year != null && name) return `${year} · ${name}`;
  if (year != null) return String(year);
  return name ?? "";
}

export function musicIsEmpty(music: MusicHalf): boolean {
  return (
    music.recent.length === 0 &&
    music.topArtists.length === 0 &&
    music.topTracks.length === 0
  );
}

export function booksAreEmpty(books: BooksHalf): boolean {
  return books.reading.length === 0 && books.finished.length === 0;
}

/** Compact distance used in the media box, such as "18m ago". */
export function formatMediaAgo(target: Date, now: Date): string {
  const elapsed = now.getTime() - target.getTime();
  if (!Number.isFinite(elapsed) || elapsed < MINUTE_MS) return "just now";
  const minutes = Math.floor(elapsed / MINUTE_MS);
  if (minutes < 60) return `${minutes}m ago`;
  const hours = Math.floor(elapsed / HOUR_MS);
  if (hours < 24) return `${hours}h ago`;
  const days = Math.floor(elapsed / DAY_MS);
  if (days < 14) return `${days}d ago`;
  return formatAppChartDay(target);
}

/**
 * A month- or year-only finish must not grow a day the reader did not record.
 * Precision matches Hardcover: 1 day, 2 month, 3 year.
 */
export function formatFinishedOn(
  value: string,
  precision: number | null,
  now: Date
): string {
  const match = /^(\d{4})-(\d{2})-(\d{2})/.exec(value);
  if (!match) return formatAppChartDay(value);
  const year = Number(match[1]);
  const month = Number(match[2]);
  const day = Number(match[3]);
  if (precision === 3) return String(year);
  if (precision === 2) return format(new Date(year, month - 1, 1), "MMM yyyy");
  const short = format(new Date(year, month - 1, day), "MMM d");
  if (year === now.getFullYear()) return short;
  return `${short}, ${year}`;
}

function clampPercent(value: number): number {
  if (!Number.isFinite(value)) return 0;
  return Math.min(100, Math.max(0, Math.round(value)));
}

export function readingProgress(input: {
  pageCount: number | null;
  progressPages: number | null;
  progressPercent: number | null;
}): ProgressView {
  if (
    input.pageCount != null &&
    input.pageCount > 0 &&
    input.progressPages != null
  ) {
    return {
      kind: "pages",
      current: input.progressPages,
      total: input.pageCount,
      percent: clampPercent((input.progressPages / input.pageCount) * 100),
    };
  }
  if (
    (input.pageCount == null || input.pageCount <= 0) &&
    input.progressPercent != null
  ) {
    return {
      kind: "percent",
      percent: clampPercent(input.progressPercent),
    };
  }
  return { kind: "none" };
}

export function progressLabel(view: ProgressView): string | null {
  if (view.kind === "pages") {
    // Past the last page, the count is from another edition.
    return view.current > view.total
      ? `p. ${view.current}`
      : `p. ${view.current} / ${view.total} (${view.percent}%)`;
  }
  if (view.kind === "percent") return `${view.percent}%`;
  return null;
}

export function starState(rating: number, index: number): StarState {
  if (rating >= index) return "full";
  if (rating >= index - 0.5) return "half";
  return "empty";
}

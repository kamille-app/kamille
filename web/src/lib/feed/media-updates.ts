/**
 * Book, Movies & TV, and Spotify playlist updates shown between activities
 * in the Feed.
 * Pure shapes and helpers; the database reads live in
 * `media-updates.server.ts`.
 */

type UpdateBase = {
  userId: string;
  authorName: string | null;
  authorUsername: string | null;
  /** Stable across reloads: the source row plus the event. */
  id: string;
  /** Calendar day the update belongs to, as YYYY-MM-DD. */
  day: string;
  /** When it was recorded. Orders updates within a day. */
  sortAt: string;
};

export type FeedBookUpdate = UpdateBase & {
  type: "book";
  event: "started" | "finished";
  entryId: string;
  /** Shelf the entry sits on now, for the link to the Books page. */
  shelf: string;
  title: string;
  authors: string;
  coverUrl: string | null;
  /** Stars, 0.5 to 5. Only on the most recent finish of the book. */
  rating: number | null;
  review: string | null;
  reviewHasSpoilers: boolean;
};

export type FeedWatchUpdate = UpdateBase & {
  type: "watch";
  /** `logged` is a diary entry; `episodes` is one show's episodes on one day. */
  event: "logged" | "episodes";
  entryId: string;
  kind: "movie" | "tv";
  /** Movies & TV section that opens this entry. */
  section: "diary" | "tv-watching" | "tv-finished" | "tv-watchlist";
  title: string;
  year: number | null;
  posterUrl: string | null;
  /** Stars, 0.5 to 5. */
  rating: number | null;
  liked: boolean;
  rewatch: boolean;
  review: string | null;
  /** Season a diary entry names, when it names one. */
  seasonNumber: number | null;
  episodeCount: number;
  /** Such as "S2 E1–E5". Null for diary entries. */
  episodeLabel: string | null;
};

type SpotifyLink = { id: string; name: string; url: string };

/**
 * Songs the owner added to one of their public Spotify playlists, grouped
 * per playlist per day. Spotify content: shown with Spotify's brand and
 * links, never to AI tools, and only until `expiresAt` (the cache's
 * lifetime). `day` is the viewer's day of `sortAt`; the page places the row
 * from `sortAt` in its own time zone, as it does activities.
 */
export type FeedPlaylistUpdate = UpdateBase & {
  type: "playlist";
  event: "added";
  playlist: SpotifyLink & { image: string | null };
  /** Songs added that day that are still in the playlist. */
  songCount: number;
  /** Newest first. At most a page's worth; the row shows fewer. */
  songs: Array<
    SpotifyLink & {
      image: string | null;
      album: SpotifyLink | null;
      artists: SpotifyLink[];
      addedAt: string;
      expiresAt: number;
    }
  >;
  /** When the playlist's own details stop being shown. */
  expiresAt: number;
  /**
   * Set by the Feed page, never by the server (`foldLikedSongs`): these songs
   * were liked that day too, and the row says so until this time.
   */
  likedUntil?: number;
};

/**
 * One completed GitHub week (Monday to Sunday in the owner's time zone).
 * Totals only: no repository names, pull request titles, or GitHub login.
 */
export type FeedGithubUpdate = UpdateBase & {
  type: "github";
  event: "week";
  monday: string;
  counts: {
    commits: number;
    prsOpened: number;
    prsMerged: number;
    prsClosed: number;
    reviews: number;
    comments: number;
    issuesOpened: number;
  };
};

export type FeedUpdate =
  FeedBookUpdate | FeedWatchUpdate | FeedPlaylistUpdate | FeedGithubUpdate;

/**
 * An update as the Feed API sends it, with the author's avatar resolved and
 * the likes and comments on it. `id` is the key they are stored under.
 */
export type FeedUpdateView = FeedUpdate & {
  authorAvatarUrl: string | null;
  likesCount: number;
  commentsCount: number;
  didUserLike: boolean;
};

/** Most updates the Feed asks for in one load. */
export const FEED_UPDATE_LIMIT = 30;

/** Hardcover precision 2 is a month, 3 a year. Neither names a day. */
export function finishNamesDay(precision: number | null): boolean {
  return precision == null || precision < 2;
}

/** Watch ratings are stored 1 to 10; the Feed shows stars. */
export function watchStars(rating: number | null): number | null {
  return rating == null ? null : rating / 2;
}

/** Book ratings come from Postgres numeric as text. */
export function bookStars(rating: string | number | null): number | null {
  if (rating == null) {
    return null;
  }
  const value = Number(rating);
  return Number.isFinite(value) && value > 0 ? value : null;
}

/** Same author line as the dashboard's recent media. */
export function authorLine(authors: readonly string[]): string {
  return authors
    .map((name) => name.trim())
    .filter(Boolean)
    .join(", ");
}

/** A Postgres date as YYYY-MM-DD, whether the driver gave text or a Date. */
export function dateOnly(value: unknown): string | null {
  if (value == null) {
    return null;
  }
  if (value instanceof Date) {
    return value.toISOString().slice(0, 10);
  }
  const match = /^(\d{4}-\d{2}-\d{2})/.exec(String(value));
  return match ? match[1] : null;
}

export function watchSection(
  kind: "movie" | "tv",
  status: string
): FeedWatchUpdate["section"] {
  if (kind === "movie") {
    return "diary";
  }
  if (status === "watchlist") {
    return "tv-watchlist";
  }
  if (status === "finished" || status === "dropped") {
    return "tv-finished";
  }
  return "tv-watching";
}

export type EpisodeRef = { seasonNumber: number; episodeNumber: number };

function byEpisode(a: EpisodeRef, b: EpisodeRef): number {
  return a.seasonNumber - b.seasonNumber || a.episodeNumber - b.episodeNumber;
}

/**
 * Short label for the episodes of one show watched on one day:
 * "S2 E5", "S2 E1–E5", "Season 2" when they skip around inside one
 * season, and "S1 E9 – S2 E2" across seasons.
 */
export function episodeRangeLabel(episodes: readonly EpisodeRef[]): string {
  const sorted = [...episodes].sort(byEpisode);
  const first = sorted[0];
  const last = sorted.at(-1);
  if (!first || !last) {
    return "";
  }
  const code = (episode: EpisodeRef) =>
    `S${episode.seasonNumber} E${episode.episodeNumber}`;
  if (sorted.length === 1) {
    return code(first);
  }
  if (first.seasonNumber === last.seasonNumber) {
    const contiguous = sorted.every(
      (episode, index) => episode.episodeNumber === first.episodeNumber + index
    );
    return contiguous
      ? `S${first.seasonNumber} E${first.episodeNumber}–E${last.episodeNumber}`
      : `Season ${first.seasonNumber}`;
  }
  return `${code(first)} – ${code(last)}`;
}

export type EpisodePlay = EpisodeRef & {
  entryId: string;
  watchedOn: string;
  createdAt: Date;
};

/**
 * Collapses episode plays into one group per show per day, so a binge,
 * or marking a whole season at once, is a single Feed item.
 */
export function groupEpisodePlays<T extends EpisodePlay>(
  plays: readonly T[]
): Array<{
  key: string;
  entryId: string;
  day: string;
  latest: Date;
  plays: T[];
}> {
  const groups = new Map<
    string,
    { key: string; entryId: string; day: string; latest: Date; plays: T[] }
  >();
  for (const play of plays) {
    const key = `${play.entryId}:${play.watchedOn}`;
    const group = groups.get(key);
    if (group) {
      group.plays.push(play);
      if (play.createdAt > group.latest) {
        group.latest = play.createdAt;
      }
    } else {
      groups.set(key, {
        key,
        entryId: play.entryId,
        day: play.watchedOn,
        latest: play.createdAt,
        plays: [play],
      });
    }
  }
  return [...groups.values()];
}

/**
 * Earliest day of updates to show beside a page of activities. With more
 * activities to come, updates stop a day before the oldest one shown, so
 * the two lists cover the same days. Otherwise there is no floor.
 */
export function updatesSince(
  startTimes: ReadonlyArray<Date | string | null>,
  hasMoreActivities: boolean
): string | null {
  if (!hasMoreActivities) {
    return null;
  }
  let oldest: number | null = null;
  for (const value of startTimes) {
    if (value == null) {
      continue;
    }
    const time = new Date(value).getTime();
    if (Number.isFinite(time) && (oldest == null || time < oldest)) {
      oldest = time;
    }
  }
  if (oldest == null) {
    return null;
  }
  return new Date(oldest - 24 * 60 * 60 * 1000).toISOString().slice(0, 10);
}

/**
 * Whether an update day belongs to this page's window. `since` is inclusive,
 * `before` is exclusive, and either may be open.
 */
export function updateDayInWindow(
  day: string,
  since: string | null,
  before: string | null
): boolean {
  if (since && day < since) {
    return false;
  }
  if (before && day >= before) {
    return false;
  }
  return true;
}

/** Newest day first, then newest recorded first. */
export function compareUpdates(a: FeedUpdate, b: FeedUpdate): number {
  if (a.day !== b.day) {
    return a.day < b.day ? 1 : -1;
  }
  if (a.sortAt !== b.sortAt) {
    return a.sortAt < b.sortAt ? 1 : -1;
  }
  return a.id < b.id ? -1 : 1;
}

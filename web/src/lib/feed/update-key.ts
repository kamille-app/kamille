/**
 * The Feed's stable id for a book, Movies & TV, playlist or GitHub week update, parsed. Likes and
 * comments on an update are stored under this key (see `schema.feed.ts`).
 * Pure, so the page and the server read it the same way.
 */
export type UpdateKey =
  | { kind: "book"; sessionId: string; event: "started" | "finished" }
  | { kind: "watch-log"; logId: string }
  | { kind: "watch-episodes"; entryId: string; day: string }
  | { kind: "spotify-playlist"; updateId: string }
  | { kind: "github-week"; accountId: string; monday: string };

const UUID = "[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}";
const BOOK = new RegExp(`^book:(${UUID}):(started|finished)$`);
const WATCH_LOG = new RegExp(`^watch-log:(${UUID})$`);
const WATCH_EPISODES = new RegExp(
  `^watch-episodes:(${UUID}):(\\d{4}-\\d{2}-\\d{2})$`
);

// Songs added to one Spotify playlist on one day. The id is Kamille's own
// (`spotify_playlist_updates.id`), so no Spotify id is stored with likes and
// comments.
const SPOTIFY_PLAYLIST = new RegExp(`^spotify-playlist:(${UUID})$`);

// One completed GitHub week. The id is Kamille's GitHub connection row, not
// the GitHub login, and the key holds no totals.
const GITHUB_WEEK = new RegExp(
  `^github-week:(${UUID}):(\\d{4}-\\d{2}-\\d{2})$`
);

/** Longest key there is: the episodes key with its day. */
export const UPDATE_KEY_MAX_LENGTH = Math.max(
  "watch-episodes:".length + 36 + 1 + 10,
  "spotify-playlist:".length + 36,
  "github-week:".length + 36 + 1 + 10
);

export function playlistUpdateKey(updateId: string): string {
  return `spotify-playlist:${updateId}`;
}

export function githubWeekUpdateKey(accountId: string, monday: string): string {
  return `github-week:${accountId}:${monday}`;
}

function realDay(value: string): boolean {
  const date = new Date(`${value}T00:00:00.000Z`);
  return (
    !Number.isNaN(date.getTime()) && date.toISOString().slice(0, 10) === value
  );
}

function isMonday(value: string): boolean {
  return new Date(`${value}T00:00:00.000Z`).getUTCDay() === 1;
}

/** Null for anything that is not exactly one of the shapes above. */
export function parseUpdateKey(value: unknown): UpdateKey | null {
  if (typeof value !== "string" || value.length > UPDATE_KEY_MAX_LENGTH) {
    return null;
  }
  const book = BOOK.exec(value);
  if (book) {
    return {
      kind: "book",
      sessionId: book[1],
      event: book[2] as "started" | "finished",
    };
  }
  const log = WATCH_LOG.exec(value);
  if (log) {
    return { kind: "watch-log", logId: log[1] };
  }
  const episodes = WATCH_EPISODES.exec(value);
  if (episodes && realDay(episodes[2])) {
    return { kind: "watch-episodes", entryId: episodes[1], day: episodes[2] };
  }
  const playlist = SPOTIFY_PLAYLIST.exec(value);
  if (playlist) {
    return { kind: "spotify-playlist", updateId: playlist[1] };
  }
  const githubWeek = GITHUB_WEEK.exec(value);
  if (githubWeek && realDay(githubWeek[2]) && isMonday(githubWeek[2])) {
    return {
      kind: "github-week",
      accountId: githubWeek[1],
      monday: githubWeek[2],
    };
  }
  return null;
}

/** Path segment for the update's API routes. */
export function updateKeyPath(key: string): string {
  return `/api/feed/updates/${encodeURIComponent(key)}`;
}

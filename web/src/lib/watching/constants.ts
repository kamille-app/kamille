/** Shared catalog. A row is a film or a TV show from TMDB. */
export const SCREEN_KINDS = ["movie", "tv"] as const;

export type ScreenKind = (typeof SCREEN_KINDS)[number];

/** Films only have a watchlist and a watched shelf. */
export const FILM_STATUSES = ["watchlist", "watched"] as const;

export type FilmStatus = (typeof FILM_STATUSES)[number];

/** TV shows move through a shelf as episodes are watched. */
export const TV_STATUSES = [
  "watchlist",
  "watching",
  "finished",
  "paused",
  "dropped",
] as const;

export type TvStatus = (typeof TV_STATUSES)[number];

export const WATCH_STATUSES = [
  "watchlist",
  "watched",
  "watching",
  "finished",
  "paused",
  "dropped",
] as const;

export type WatchStatus = (typeof WATCH_STATUSES)[number];

/**
 * Who can see a title's watches: diary entries and episodes watched.
 * Matches books and workouts. Friends see shared watches in their Feed
 * (`followers` is the stored name for friends).
 */
export const WATCH_VISIBILITIES = ["public", "followers", "private"] as const;

export type WatchVisibility = (typeof WATCH_VISIBILITIES)[number];

/** New titles stay private until the owner picks a sharing default. */
export const DEFAULT_WATCH_VISIBILITY: WatchVisibility = "private";

export const WATCH_IMPORT_SOURCES = ["letterboxd"] as const;

export type WatchImportSource = (typeof WATCH_IMPORT_SOURCES)[number];

/** A diary row can name a whole show, one season, or neither. */
export const LOG_TARGETS = ["show", "season"] as const;

export type LogTarget = (typeof LOG_TARGETS)[number];

/** At most four favourites per user, separately for films and shows. */
export const MAX_FAVOURITES = 4;

/** Half-star ratings are stored as 1 to 10. 10 is five stars. */
export const MIN_RATING = 1;
export const MAX_RATING = 10;

/**
 * TMDB still-airing statuses. Anything else, including Ended, Canceled,
 * Planned, and Pilot, uses the ordinary 30-day cache window.
 */
export const AIRING_TV_STATUSES = [
  "Returning Series",
  "In Production",
] as const;

/** A show that will not air more episodes can be marked finished. */
export const ENDED_TV_STATUSES = ["Ended", "Canceled"] as const;

export const DAY_MS = 24 * 60 * 60 * 1000;

/** A stored title is refreshed in the background once it is older than this. */
export const DETAIL_MAX_AGE_MS = 30 * DAY_MS;

/** A show that is still airing, and its current season, refresh after a day. */
export const AIRING_MAX_AGE_MS = DAY_MS;

/** The daily job refreshes referenced rows older than this. */
export const JOB_REFRESH_AGE_MS = 150 * DAY_MS;

/**
 * TMDB's terms forbid keeping their data longer than six months.
 * A failed refresh past this age clears the TMDB-sourced fields.
 */
export const MAX_CACHE_AGE_MS = 180 * DAY_MS;

export const POSTER_SIZE_PREFERENCE = ["w342", "w185", "original"] as const;
export const BACKDROP_SIZE_PREFERENCE = ["w780", "w1280", "original"] as const;

export const DEFAULT_IMAGE_BASE = "https://image.tmdb.org/t/p/";

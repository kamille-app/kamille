import { TV_SECTIONS, type SectionId } from "@/components/watching/sections";
import {
  formatAppCalendarDate,
  formatAppChartDay,
  localCalendarDay,
} from "@/lib/datetime";

export const SHOW_STATUSES = [
  "watchlist",
  "watching",
  "paused",
  "dropped",
  "finished",
] as const;

export type ShowStatus = (typeof SHOW_STATUSES)[number];

export const DIARY_SORTS = [
  { id: "date", label: "By date watched" },
  { id: "rating", label: "By rating" },
  { id: "title", label: "By title" },
] as const;

export type DiarySort = (typeof DIARY_SORTS)[number]["id"];

export const RATING_BUCKETS = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10] as const;

export type CatalogSummary = {
  id: string;
  kind: "movie" | "tv";
  tmdbId: number;
  imdbId: string | null;
  title: string;
  originalTitle: string | null;
  year: number | null;
  releaseDate: string | null;
  overview: string | null;
  posterPath: string | null;
  backdropPath: string | null;
  posterUrl: string | null;
  backdropUrl: string | null;
  director: string | null;
  runtimeMinutes: number | null;
  genres: { id: number; name: string }[];
  detailFetched: boolean;
  detailsExpired: boolean;
};

export type TitleDetail = CatalogSummary & {
  credits: { id: number; name: string }[];
};

export type SeasonProgress = {
  seasonNumber: number;
  watched: number;
  aired: number;
};

export type ShowProgress = {
  watched: number;
  aired: number;
  seasons: SeasonProgress[];
};

export type NextEpisode = {
  id: string;
  seasonNumber: number;
  episodeNumber: number;
  name: string | null;
  airDate: string | null;
};

export type UpcomingEpisode = {
  seasonNumber: number;
  episodeNumber: number;
  airDate: string;
};

export type SeasonRating = {
  seasonNumber: number;
  rating: number;
  version: number;
};

export type WatchEntry = {
  id: string;
  kind: "movie" | "tv";
  status: string;
  rating: number | null;
  liked: boolean;
  favouritePosition: number | null;
  /** Who sees this title's watches. Friends get shared ones in their Feed. */
  visibility: WatchVisibility;
  importSource: string | null;
  version: number;
  title: CatalogSummary;
  lastWatchedOn: string | null;
  logCount: number;
  progress?: ShowProgress | null;
  nextEpisode?: NextEpisode | null;
  upcomingEpisode?: UpcomingEpisode | null;
  seasonRatings?: SeasonRating[];
};

export type WatchEpisode = {
  id: string;
  tmdbId: number | null;
  episodeNumber: number;
  name: string | null;
  airDate: string | null;
  runtimeMinutes: number | null;
  watched: boolean;
  watchedOn: string | null;
  aired: boolean;
};

export type WatchSeason = {
  id: string;
  tmdbId: number | null;
  seasonNumber: number;
  name: string | null;
  airDate: string | null;
  episodeCount: number | null;
  posterPath: string | null;
  posterUrl: string | null;
  rating: number | null;
  ratingVersion: number | null;
  episodes: WatchEpisode[];
};

export type WatchLog = {
  id: string;
  entryId: string;
  watchedOn: string | null;
  loggedAt: string;
  rating: number | null;
  rewatch: boolean;
  review: string | null;
  tags: string[];
  version: number;
  title: CatalogSummary;
  target?: "show" | "season" | null;
  seasonNumber?: number | null;
};

export type WatchingStats = {
  year: number;
  filmsWatched: number;
  minutesWatched: number;
  hoursWatched: number;
  averageRating: number | null;
  ratingCount: number;
  distribution: Record<(typeof RATING_BUCKETS)[number], number>;
};

export type MoviesPreview = {
  entries: WatchEntry[];
  logs: WatchLog[];
  stats: WatchingStats;
  titles: Record<string, TitleDetail>;
  catalog: CatalogSummary[];
  seasons?: Record<string, WatchSeason[]>;
  selectedTitle?: string;
};

export function isTvSection(section: SectionId): boolean {
  return TV_SECTIONS.some((item) => item.id === section);
}

export function sectionForEntry(entry: WatchEntry): SectionId {
  if (entry.kind === "tv") {
    if (entry.status === "watchlist") {
      return "tv-watchlist";
    }
    if (entry.status === "finished" || entry.status === "dropped") {
      return "tv-finished";
    }
    return "tv-watching";
  }
  return entry.status === "watchlist" ? "watchlist" : "watched";
}

export function episodeCode(
  seasonNumber: number,
  episodeNumber: number
): string {
  return `S${seasonNumber}E${episodeNumber}`;
}

export function episodeName(episode: {
  episodeNumber: number;
  name: string | null;
}): string {
  const name = episode.name?.trim();
  return name ? name : `Episode ${episode.episodeNumber}`;
}

export type EpisodeOp =
  | { token: string; kind: "tick" | "untick"; target: string }
  | {
      token: string;
      kind: "season";
      target: number;
      watchedOn: string | null;
    }
  | {
      token: string;
      kind: "upTo";
      target: { seasonNumber: number; episodeNumber: number };
      watchedOn: string | null;
    }
  | { token: string; kind: "rating"; target: number; value: number | null };

export type WatchVisibility = "public" | "followers" | "private";

export const VISIBILITY_LABELS: Record<WatchVisibility, string> = {
  private: "Only me",
  followers: "Friends",
  public: "Everyone",
};

/**
 * Choices for a title or the account default. Nothing shows watches to
 * people who aren't your friends yet, so "Everyone" is only listed for a
 * title that already has it. `followers` is the stored name for friends.
 */
export function visibilityChoices(current: WatchVisibility): WatchVisibility[] {
  return current === "public"
    ? ["private", "followers", "public"]
    : ["private", "followers"];
}

export type FieldOp =
  | { token: string; kind: "status"; value: string }
  | { token: string; kind: "rating"; value: number | null }
  | { token: string; kind: "liked"; value: boolean }
  | { token: string; kind: "visibility"; value: WatchVisibility };

/** Shelf entry with unsaved status, show rating, and like clicks painted on. */
export function applyFieldOps(
  entry: WatchEntry,
  ops: readonly FieldOp[]
): WatchEntry {
  return ops.reduce((current, op) => {
    if (op.kind === "status") {
      return { ...current, status: op.value };
    }
    if (op.kind === "rating") {
      return { ...current, rating: op.value };
    }
    if (op.kind === "visibility") {
      return { ...current, visibility: op.value };
    }
    return { ...current, liked: op.value };
  }, entry);
}

function mapSeasonEpisodes(
  seasons: WatchSeason[],
  map: (episode: WatchEpisode, season: WatchSeason) => WatchEpisode
): WatchSeason[] {
  return seasons.map((season) => ({
    ...season,
    episodes: season.episodes.map((episode) => map(episode, season)),
  }));
}

/** A mark dates only the episodes it newly marks, as the server does. */
function markWatched(
  episode: WatchEpisode,
  watchedOn: string | null
): WatchEpisode {
  return episode.watched ? episode : { ...episode, watched: true, watchedOn };
}

function episodeInUpTo(
  season: WatchSeason,
  episode: WatchEpisode,
  limit: { seasonNumber: number; episodeNumber: number }
): boolean {
  if (limit.seasonNumber === 0) {
    return (
      season.seasonNumber === 0 && episode.episodeNumber <= limit.episodeNumber
    );
  }
  if (season.seasonNumber === 0) {
    return false;
  }
  if (season.seasonNumber < limit.seasonNumber) {
    return true;
  }
  return (
    season.seasonNumber === limit.seasonNumber &&
    episode.episodeNumber <= limit.episodeNumber
  );
}

/**
 * Body for POST /api/watching/entries/:id/episodes. A watched mark carries
 * the viewer's own calendar day: left out, the server would pick one without
 * knowing the viewer's clock, and an evening watch in New York would land on
 * the next day. A date already in the body stands, null included: that is
 * a watch whose day isn't known. An unwatch carries no date.
 */
export function episodeMarkBody<
  T extends { watched: boolean; watchedOn?: string | null },
>(body: T, today = localCalendarDay()): T & { watchedOn?: string | null } {
  return body.watched ? { watchedOn: today, ...body } : body;
}

/** Server list with the person's unsaved clicks painted on, oldest first. */
export function applyEpisodeOps(
  seasons: WatchSeason[],
  ops: readonly EpisodeOp[],
  today = localCalendarDay()
): WatchSeason[] {
  return ops.reduce(
    (current, op) => applyEpisodeOp(current, op, today),
    seasons
  );
}

function applyEpisodeOp(
  seasons: WatchSeason[],
  op: EpisodeOp,
  today: string
): WatchSeason[] {
  if (op.kind === "tick" || op.kind === "untick") {
    const watched = op.kind === "tick";
    return mapSeasonEpisodes(seasons, (episode) =>
      episode.id === op.target
        ? watched
          ? markWatched(episode, today)
          : { ...episode, watched: false, watchedOn: null }
        : episode
    );
  }
  if (op.kind === "season") {
    return mapSeasonEpisodes(seasons, (episode, season) =>
      season.seasonNumber === op.target && episode.aired
        ? markWatched(episode, op.watchedOn)
        : episode
    );
  }
  if (op.kind === "upTo") {
    return mapSeasonEpisodes(seasons, (episode, season) =>
      episode.aired && episodeInUpTo(season, episode, op.target)
        ? markWatched(episode, op.watchedOn)
        : episode
    );
  }
  if (op.kind === "rating") {
    return seasons.map((season) =>
      season.seasonNumber === op.target
        ? {
            ...season,
            rating: op.value == null ? null : ratingFromStars(op.value),
          }
        : season
    );
  }
  return seasons;
}

/** The fields the season caption reads. A full shelf entry satisfies this. */
export type SeasonProgressSource = {
  progress?: { seasons: SeasonProgress[] } | null;
  nextEpisode?: { seasonNumber: number } | null;
};

export function focusSeason(
  entry: SeasonProgressSource
): SeasonProgress | null {
  const seasons = (entry.progress?.seasons ?? []).filter(
    (season) => season.seasonNumber !== 0 && season.aired > 0
  );
  const next = entry.nextEpisode;
  if (next && next.seasonNumber !== 0) {
    return (
      seasons.find((season) => season.seasonNumber === next.seasonNumber) ??
      null
    );
  }
  return seasons.at(-1) ?? null;
}

export function progressCaption(entry: SeasonProgressSource): string | null {
  const season = focusSeason(entry);
  if (!season) {
    return null;
  }
  return `Season ${season.seasonNumber} · Ep ${season.watched} of ${season.aired}`;
}

export function progressPercent(entry: SeasonProgressSource): number {
  const season = focusSeason(entry);
  if (!season || season.aired <= 0) {
    return 0;
  }
  return Math.round(
    (Math.min(season.watched, season.aired) / season.aired) * 100
  );
}

export function nextEpisodeLabel(entry: WatchEntry): string {
  const next = entry.nextEpisode;
  if (next) {
    return `Up next ${episodeCode(next.seasonNumber, next.episodeNumber)}`;
  }
  const upcoming = entry.upcomingEpisode;
  if (upcoming) {
    const when = formatAppChartDay(upcoming.airDate);
    const code = episodeCode(upcoming.seasonNumber, upcoming.episodeNumber);
    return when ? `Next ${code} · ${when}` : `Next ${code}`;
  }
  return "Caught up";
}

export function markEpisodeLabel(entry: WatchEntry): string | null {
  const next = entry.nextEpisode;
  if (!next) {
    return null;
  }
  return `Mark ${episodeCode(next.seasonNumber, next.episodeNumber)} watched`;
}

export function showStatusLabel(status: string): string {
  switch (status) {
    case "watchlist":
      return "Watchlist";
    case "watching":
      return "Watching";
    case "paused":
      return "Paused";
    case "dropped":
      return "Dropped";
    case "finished":
      return "Finished";
    case "watched":
      return "Watched";
    default:
      return status;
  }
}

export function moviesSectionSearch(section: SectionId): {
  to: "/dashboard/movies";
  search: { section: SectionId };
} {
  return { to: "/dashboard/movies", search: { section } };
}

export function starsFromRating(rating: number | null): number | null {
  if (rating == null) {
    return null;
  }
  return rating / 2;
}

export function ratingFromStars(stars: number | null): number | null {
  if (stars == null) {
    return null;
  }
  return Math.round(stars * 2);
}

export function formatHours(hours: number): string {
  const rounded = Math.round(hours * 100) / 100;
  return `${rounded}h`;
}

export function formatStars(rating: number | null): string | null {
  const stars = starsFromRating(rating);
  return stars == null ? null : stars.toFixed(1);
}

export function directorNames(
  source:
    | {
        director?: string | null;
        credits?: { name: string }[];
      }
    | undefined
): string | null {
  if (source?.director) {
    return source.director;
  }
  const names = (source?.credits ?? [])
    .map((credit) => credit.name.trim())
    .filter((name) => name.length > 0);
  return names.length > 0 ? names.join(", ") : null;
}

export function runtimeLabel(
  minutes: number | null | undefined
): string | null {
  return minutes == null ? null : `${minutes} min`;
}

export function watchedLabel(value: string | null): string {
  if (!value) {
    return "Date unknown";
  }
  return formatAppCalendarDate(value) ?? value;
}

export function watchKind(log: WatchLog): string {
  return log.rewatch ? "Rewatch" : "First watch";
}

export function parseTags(value: string): string[] {
  const seen = new Set<string>();
  const tags: string[] = [];
  for (const part of value.split(",")) {
    const tag = part.trim();
    if (tag.length === 0 || seen.has(tag.toLowerCase())) {
      continue;
    }
    seen.add(tag.toLowerCase());
    tags.push(tag);
  }
  return tags;
}

export function filmLogs(logs: WatchLog[]): WatchLog[] {
  return logs.filter((log) => log.title.kind === "movie");
}

export function sortDiary(logs: WatchLog[], sort: DiarySort): WatchLog[] {
  return [...logs].sort((a, b) => {
    if (sort === "title") {
      const byTitle = a.title.title.localeCompare(b.title.title);
      if (byTitle !== 0) {
        return byTitle;
      }
    }
    if (sort === "rating") {
      const byRating = (b.rating ?? -1) - (a.rating ?? -1);
      if (byRating !== 0) {
        return byRating;
      }
    }
    const byDate = (b.watchedOn ?? "").localeCompare(a.watchedOn ?? "");
    if (byDate !== 0) {
      return byDate;
    }
    return b.loggedAt.localeCompare(a.loggedAt);
  });
}

export function logsForEntry(logs: WatchLog[], entryId: string): WatchLog[] {
  return logs
    .filter((log) => log.entryId === entryId)
    .sort((a, b) => {
      if (a.watchedOn == null || b.watchedOn == null) {
        if (a.watchedOn == null && b.watchedOn == null) {
          return b.loggedAt.localeCompare(a.loggedAt);
        }
        return a.watchedOn == null ? 1 : -1;
      }
      const byWatch = b.watchedOn.localeCompare(a.watchedOn);
      if (byWatch !== 0) {
        return byWatch;
      }
      return b.loggedAt.localeCompare(a.loggedAt);
    });
}

export function nextDiarySort(sort: DiarySort): DiarySort {
  const index = DIARY_SORTS.findIndex((item) => item.id === sort);
  return DIARY_SORTS[(index + 1) % DIARY_SORTS.length]?.id ?? "date";
}

export function sortLabel(sort: DiarySort): string {
  return (
    DIARY_SORTS.find((item) => item.id === sort)?.label ?? "By date watched"
  );
}

export function reviewCaption(log: WatchLog): string {
  const when = log.watchedOn
    ? (formatAppCalendarDate(log.watchedOn) ?? log.watchedOn)
    : "an undated watch";
  const kind = log.rewatch ? "rewatch" : "first watch";
  return `For the ${when} ${kind}`;
}

export function emptyDistribution(): WatchingStats["distribution"] {
  return {
    1: 0,
    2: 0,
    3: 0,
    4: 0,
    5: 0,
    6: 0,
    7: 0,
    8: 0,
    9: 0,
    10: 0,
  };
}

function slot(n: number, group: number): string {
  return `${String(group).padStart(8, "0")}-0000-4000-8000-${String(n).padStart(12, "0")}`;
}

type DesignFilm = {
  n: number;
  title: string;
  year: number;
  director: string;
  runtime: number;
  genres: string[];
  poster: string;
  tmdbId: number;
  status: "watched" | "watchlist";
  watchedOn?: string;
  olderOn?: string;
  stars?: number;
  liked?: boolean;
  rewatch?: boolean;
  favourite?: number;
  review?: string;
  tags?: string[];
};

const SHOW_POSTERS = [
  "/assets/sample-corridor.svg",
  "/assets/sample-citrus.svg",
  "/assets/sample-pines.svg",
];

const DESIGN_FILMS: DesignFilm[] = [
  {
    n: 1,
    title: "About Time",
    year: 2013,
    director: "Richard Curtis",
    runtime: 123,
    genres: ["Romance", "Drama"],
    poster: "/assets/sample-coast.svg",
    tmdbId: 122906,
    status: "watched",
    watchedOn: "2025-12-24",
    stars: 5,
    liked: true,
    rewatch: true,
    favourite: 1,
    review: "Warm, disarming, and quietly devastating in the final act.",
    tags: ["comfort", "rewatch"],
  },
  {
    n: 2,
    title: "Parasite",
    year: 2019,
    director: "Bong Joon-ho",
    runtime: 132,
    genres: ["Thriller", "Drama"],
    poster: "/assets/sample-stairs.svg",
    tmdbId: 496243,
    status: "watched",
    watchedOn: "2025-11-08",
    olderOn: "2020-02-14",
    stars: 5,
    liked: true,
    rewatch: true,
    favourite: 2,
    review:
      "Not a single wasted frame. The tonal shift at the midpoint still hits.",
    tags: ["korean cinema", "masterpiece"],
  },
  {
    n: 3,
    title: "Spirited Away",
    year: 2001,
    director: "Hayao Miyazaki",
    runtime: 125,
    genres: ["Animation", "Fantasy"],
    poster: "/assets/sample-lanterns.svg",
    tmdbId: 129,
    status: "watched",
    watchedOn: "2025-10-31",
    stars: 5,
    liked: true,
    rewatch: true,
    favourite: 3,
    review: "The train scene over the water remains unmatched.",
    tags: ["ghibli", "animation"],
  },
  {
    n: 4,
    title: "Memories of Murder",
    year: 2003,
    director: "Bong Joon-ho",
    runtime: 131,
    genres: ["Crime", "Mystery"],
    poster: "/assets/sample-rain.svg",
    tmdbId: 11423,
    status: "watched",
    watchedOn: "2025-09-20",
    stars: 4.5,
    liked: true,
    rewatch: false,
    favourite: 4,
    review: "Rain-soaked, darkly funny, and haunted by its final shot.",
    tags: ["korean cinema", "noir"],
  },
  {
    n: 5,
    title: "The Karate Kid",
    year: 2010,
    director: "Harald Zwart",
    runtime: 140,
    genres: ["Action", "Drama"],
    poster: "/assets/sample-summit.svg",
    tmdbId: 38575,
    status: "watched",
    watchedOn: "2025-08-15",
    stars: 4,
    liked: false,
    rewatch: true,
    review: "Surprisingly heartfelt training montage and great score.",
    tags: ["sports", "nostalgia"],
  },
  {
    n: 6,
    title: "McFarland, USA",
    year: 2015,
    director: "Niki Caro",
    runtime: 129,
    genres: ["Drama", "Sport"],
    poster: "/assets/sample-track.svg",
    tmdbId: 251516,
    status: "watched",
    watchedOn: "2025-07-04",
    stars: 4,
    liked: true,
    rewatch: false,
    review: "Earnest, grounded, and genuinely moving.",
    tags: ["sports", "uplifting"],
  },
  {
    n: 7,
    title: "The Pursuit of Happyness",
    year: 2006,
    director: "Gabriele Muccino",
    runtime: 117,
    genres: ["Drama", "Biography"],
    poster: "/assets/sample-windows.svg",
    tmdbId: 1402,
    status: "watched",
    watchedOn: "2025-06-19",
    stars: 4.5,
    liked: true,
    rewatch: false,
    review: "Relentless tension that earns every ounce of its ending.",
    tags: ["drama"],
  },
  {
    n: 8,
    title: "Mother",
    year: 2009,
    director: "Bong Joon-ho",
    runtime: 129,
    genres: ["Thriller", "Mystery"],
    poster: "/assets/sample-poppy.svg",
    tmdbId: 37897,
    status: "watched",
    watchedOn: "2025-05-30",
    stars: 4.5,
    liked: false,
    rewatch: false,
    review: "Kim Hye-ja gives an unforgettable lead performance.",
    tags: ["korean cinema"],
  },
  {
    n: 9,
    title: "Annie Hall",
    year: 1977,
    director: "Woody Allen",
    runtime: 93,
    genres: ["Comedy", "Romance"],
    poster: "/assets/sample-duet.svg",
    tmdbId: 703,
    status: "watchlist",
    tags: ["classic"],
  },
  {
    n: 10,
    title: "Food, Inc. 2",
    year: 2023,
    director: "Robert Kenner",
    runtime: 94,
    genres: ["Documentary"],
    poster: "/assets/sample-orchard.svg",
    tmdbId: 1139411,
    status: "watchlist",
    tags: ["documentary"],
  },
];

function summaryOf(film: DesignFilm): CatalogSummary {
  return {
    id: slot(film.n, 1),
    kind: "movie",
    tmdbId: film.tmdbId,
    imdbId: null,
    title: film.title,
    originalTitle: film.title,
    year: film.year,
    releaseDate: null,
    overview: null,
    posterPath: null,
    backdropPath: null,
    posterUrl: film.poster,
    backdropUrl: null,
    director: film.director,
    runtimeMinutes: film.runtime,
    genres: film.genres.map((name, index) => ({
      id: film.n * 10 + index,
      name,
    })),
    detailFetched: true,
    detailsExpired: false,
  };
}

function detailOf(film: DesignFilm): TitleDetail {
  return {
    ...summaryOf(film),
    credits: [{ id: film.n, name: film.director }],
  };
}

function logOf(
  film: DesignFilm,
  watchedOn: string,
  rewatch: boolean,
  group: number
): WatchLog {
  const summary = summaryOf(film);
  return {
    id: slot(film.n, group),
    entryId: slot(film.n, 2),
    watchedOn,
    loggedAt: `${watchedOn}T12:00:00.000Z`,
    rating: film.stars == null ? null : ratingFromStars(film.stars),
    rewatch,
    review: rewatch || !film.olderOn ? (film.review ?? null) : null,
    tags: rewatch || !film.olderOn ? (film.tags ?? []) : [],
    version: 1,
    title: summary,
  };
}

type DesignShow = {
  n: number;
  title: string;
  year: number;
  creator: string;
  genres: string[];
  poster: string;
  tmdbId: number;
  status: ShowStatus;
  stars?: number;
  liked?: boolean;
  review?: string;
  watchedOn?: string;
  progress?: ShowProgress | null;
  nextEpisode?: NextEpisode | null;
  upcomingEpisode?: UpcomingEpisode | null;
  seasonRatings?: SeasonRating[];
  seasons?: WatchSeason[];
};

function episodeId(show: number, season: number, episode: number): string {
  return slot(show * 1000 + season * 100 + episode, 5);
}

function designEpisodes(
  show: number,
  seasonNumber: number,
  count: number,
  watchedThrough: number,
  unairedFrom: number | null
): WatchEpisode[] {
  return Array.from({ length: count }, (_, index) => {
    const episodeNumber = index + 1;
    const unaired = unairedFrom != null && episodeNumber >= unairedFrom;
    const watched = !unaired && episodeNumber <= watchedThrough;
    const day = String(Math.min(episodeNumber, 28)).padStart(2, "0");
    return {
      id: episodeId(show, seasonNumber, episodeNumber),
      tmdbId: null,
      episodeNumber,
      name:
        seasonNumber === 0 && episodeNumber === 1
          ? null
          : `Episode ${episodeNumber}`,
      airDate: unaired
        ? "2099-03-14"
        : `2024-${String(seasonNumber + 1).padStart(2, "0")}-${day}`,
      runtimeMinutes: seasonNumber === 0 ? 12 : 48,
      watched,
      watchedOn: watched ? "2025-11-02" : null,
      aired: !unaired,
    };
  });
}

function designSeason(
  show: number,
  seasonNumber: number,
  count: number,
  watchedThrough: number,
  unairedFrom: number | null,
  rating: number | null
): WatchSeason {
  const episodes = designEpisodes(
    show,
    seasonNumber,
    count,
    watchedThrough,
    unairedFrom
  );
  return {
    id: slot(show * 50 + seasonNumber, 6),
    tmdbId: null,
    seasonNumber,
    name: seasonNumber === 0 ? "Specials" : `Season ${seasonNumber}`,
    airDate: null,
    episodeCount: count,
    posterPath: null,
    posterUrl: null,
    rating,
    ratingVersion: rating == null ? null : 1,
    episodes,
  };
}

const DESIGN_SHOWS: DesignShow[] = [
  {
    n: 11,
    title: "Severance",
    year: 2022,
    creator: "Dan Erickson",
    genres: ["Sci-Fi", "Thriller"],
    poster: "/assets/sample-corridor.svg",
    tmdbId: 95396,
    status: "watching",
    stars: 5,
    liked: true,
    review: "Immaculate production design and slow-burn dread.",
    watchedOn: "2025-12-20",
    progress: {
      watched: 15,
      aired: 17,
      seasons: [
        { seasonNumber: 1, watched: 9, aired: 9 },
        { seasonNumber: 2, watched: 6, aired: 8 },
      ],
    },
    nextEpisode: {
      id: episodeId(11, 2, 7),
      seasonNumber: 2,
      episodeNumber: 7,
      name: "Episode 7",
      airDate: "2025-02-14",
    },
    seasonRatings: [
      { seasonNumber: 1, rating: 10, version: 1 },
      { seasonNumber: 2, rating: 9, version: 1 },
    ],
    seasons: [
      designSeason(11, 1, 9, 9, null, 10),
      designSeason(11, 2, 9, 6, 9, 9),
      designSeason(11, 0, 2, 1, null, null),
    ],
  },
  {
    n: 12,
    title: "The Bear",
    year: 2022,
    creator: "Christopher Storer",
    genres: ["Drama", "Comedy"],
    poster: "/assets/sample-citrus.svg",
    tmdbId: 136315,
    status: "watching",
    stars: 4.5,
    liked: true,
    review: 'Season 2 "Forks" is peak television.',
    watchedOn: "2025-12-18",
    progress: {
      watched: 28,
      aired: 30,
      seasons: [
        { seasonNumber: 1, watched: 8, aired: 8 },
        { seasonNumber: 2, watched: 10, aired: 10 },
        { seasonNumber: 3, watched: 8, aired: 10 },
      ],
    },
    nextEpisode: {
      id: episodeId(12, 3, 9),
      seasonNumber: 3,
      episodeNumber: 9,
      name: "Episode 9",
      airDate: "2024-07-03",
    },
    seasonRatings: [
      { seasonNumber: 1, rating: 9, version: 1 },
      { seasonNumber: 2, rating: 10, version: 1 },
      { seasonNumber: 3, rating: 8, version: 1 },
    ],
  },
  {
    n: 13,
    title: "Shōgun",
    year: 2024,
    creator: "Rachel Kondo",
    genres: ["Drama", "History"],
    poster: "/assets/sample-pines.svg",
    tmdbId: 126308,
    status: "watching",
    stars: 5,
    liked: true,
    review: "Every conversation feels like a duel.",
    watchedOn: "2025-12-12",
    progress: {
      watched: 9,
      aired: 10,
      seasons: [{ seasonNumber: 1, watched: 9, aired: 10 }],
    },
    nextEpisode: {
      id: episodeId(13, 1, 10),
      seasonNumber: 1,
      episodeNumber: 10,
      name: "Episode 10",
      airDate: "2024-04-23",
    },
    seasonRatings: [{ seasonNumber: 1, rating: 10, version: 1 }],
  },
  {
    n: 14,
    title: "Andor",
    year: 2022,
    creator: "Tony Gilroy",
    genres: ["Sci-Fi", "Drama"],
    poster: "/assets/sample-corridor.svg",
    tmdbId: 83867,
    status: "watching",
    stars: 4.5,
    progress: {
      watched: 6,
      aired: 6,
      seasons: [{ seasonNumber: 2, watched: 6, aired: 6 }],
    },
    nextEpisode: null,
    upcomingEpisode: {
      seasonNumber: 2,
      episodeNumber: 7,
      airDate: "2099-03-14",
    },
  },
  {
    n: 15,
    title: "The Last of Us",
    year: 2023,
    creator: "Craig Mazin",
    genres: ["Drama"],
    poster: "/assets/sample-citrus.svg",
    tmdbId: 100088,
    status: "paused",
    stars: 4,
    progress: {
      watched: 3,
      aired: 7,
      seasons: [{ seasonNumber: 2, watched: 3, aired: 7 }],
    },
    nextEpisode: {
      id: episodeId(15, 2, 4),
      seasonNumber: 2,
      episodeNumber: 4,
      name: "Episode 4",
      airDate: "2025-05-04",
    },
  },
  {
    n: 16,
    title: "The Witcher",
    year: 2019,
    creator: "Lauren Schmidt Hissrich",
    genres: ["Fantasy"],
    poster: "/assets/sample-pines.svg",
    tmdbId: 71912,
    status: "dropped",
    stars: 3,
  },
];

const FINISHED_SHOWS = [
  ["Breaking Bad", 2008, "Vince Gilligan"],
  ["The Sopranos", 1999, "David Chase"],
  ["The Office", 2005, "Greg Daniels"],
  ["Chernobyl", 2019, "Craig Mazin"],
  ["True Detective", 2014, "Nic Pizzolatto"],
  ["Band of Brothers", 2001, "Tom Hanks"],
  ["The Crown", 2016, "Peter Morgan"],
  ["Atlanta", 2016, "Donald Glover"],
  ["Better Call Saul", 2015, "Peter Gould"],
  ["Dark", 2017, "Baran bo Odar"],
  ["The Queen's Gambit", 2020, "Scott Frank"],
] as const;

const WATCHLIST_SHOWS = [
  ["Fleabag", 2016, "Phoebe Waller-Bridge"],
  ["The Wire", 2002, "David Simon"],
  ["Mad Men", 2007, "Matthew Weiner"],
  ["Succession", 2018, "Jesse Armstrong"],
] as const;

function showFromTuple(
  n: number,
  row: readonly [string, number, string],
  status: ShowStatus,
  posterIndex: number
): DesignShow {
  return {
    n,
    title: row[0],
    year: row[1],
    creator: row[2],
    genres: ["Drama"],
    poster: SHOW_POSTERS[posterIndex % SHOW_POSTERS.length],
    tmdbId: 200000 + n,
    status,
    stars: status === "finished" ? 4.5 : undefined,
  };
}

function summaryOfShow(show: DesignShow): CatalogSummary {
  return {
    id: slot(show.n, 1),
    kind: "tv",
    tmdbId: show.tmdbId,
    imdbId: null,
    title: show.title,
    originalTitle: show.title,
    year: show.year,
    releaseDate: null,
    overview: null,
    posterPath: null,
    backdropPath: null,
    posterUrl: show.poster,
    backdropUrl: null,
    director: show.creator,
    runtimeMinutes: null,
    genres: show.genres.map((name, index) => ({
      id: show.n * 10 + index,
      name,
    })),
    detailFetched: true,
    detailsExpired: false,
  };
}

function buildDesignPreview(): MoviesPreview {
  const entries: WatchEntry[] = [];
  const logs: WatchLog[] = [];
  const titles: Record<string, TitleDetail> = {};
  const catalog: CatalogSummary[] = [];
  for (const film of DESIGN_FILMS) {
    const summary = summaryOf(film);
    catalog.push(summary);
    titles[summary.id] = detailOf(film);
    const filmLogsForEntry: WatchLog[] = [];
    if (film.watchedOn) {
      filmLogsForEntry.push(
        logOf(film, film.watchedOn, film.rewatch ?? false, 3)
      );
    }
    if (film.olderOn) {
      filmLogsForEntry.push(logOf(film, film.olderOn, false, 4));
    }
    logs.push(...filmLogsForEntry);
    entries.push({
      id: slot(film.n, 2),
      kind: "movie",
      status: film.status,
      rating: film.stars == null ? null : ratingFromStars(film.stars),
      liked: film.liked ?? false,
      favouritePosition: film.favourite ?? null,
      visibility: "private",
      importSource: null,
      version: 1,
      title: summary,
      lastWatchedOn: film.watchedOn ?? null,
      logCount: filmLogsForEntry.length,
    });
  }
  const seasons: Record<string, WatchSeason[]> = {};
  const shows = [
    ...DESIGN_SHOWS,
    ...FINISHED_SHOWS.map((row, index) =>
      showFromTuple(17 + index, row, "finished", index)
    ),
    ...WATCHLIST_SHOWS.map((row, index) =>
      showFromTuple(40 + index, row, "watchlist", index)
    ),
  ];
  for (const show of shows) {
    const summary = summaryOfShow(show);
    catalog.push(summary);
    titles[summary.id] = {
      ...summary,
      credits: [{ id: show.n, name: show.creator }],
    };
    const entryId = slot(show.n, 2);
    if (show.seasons) {
      seasons[entryId] = show.seasons;
    }
    if (show.review && show.watchedOn) {
      logs.push({
        id: slot(show.n, 3),
        entryId,
        watchedOn: show.watchedOn,
        loggedAt: `${show.watchedOn}T12:00:00.000Z`,
        rating: show.stars == null ? null : ratingFromStars(show.stars),
        rewatch: false,
        review: show.review,
        tags: [],
        version: 1,
        title: summary,
        target: "show",
        seasonNumber: null,
      });
    }
    entries.push({
      id: entryId,
      kind: "tv",
      status: show.status,
      rating: show.stars == null ? null : ratingFromStars(show.stars),
      liked: show.liked ?? false,
      favouritePosition: null,
      visibility: "private",
      importSource: null,
      version: 1,
      title: summary,
      lastWatchedOn: show.watchedOn ?? null,
      logCount: show.review ? 1 : 0,
      progress: show.progress ?? null,
      nextEpisode: show.nextEpisode ?? null,
      upcomingEpisode: show.upcomingEpisode ?? null,
      seasonRatings: show.seasonRatings ?? [],
    });
  }
  return {
    entries,
    logs,
    titles,
    catalog,
    seasons,
    selectedTitle: "Parasite",
    stats: {
      year: 2026,
      filmsWatched: 24,
      minutesWatched: 186 * 60,
      hoursWatched: 186,
      averageRating: 9,
      ratingCount: 24,
      distribution: {
        1: 12,
        2: 15,
        3: 20,
        4: 28,
        5: 36,
        6: 45,
        7: 58,
        8: 75,
        9: 100,
        10: 86,
      },
    },
  };
}

export const designMoviesPreview: MoviesPreview = buildDesignPreview();

import type { ScreenKind } from "@/lib/watching/constants";

export const LETTERBOXD_IMPORT_SOURCE = "letterboxd" as const;

/** Staged rows are removed when the import finishes, or after this long. */
export const LETTERBOXD_STAGED_TTL_MS = 7 * 24 * 60 * 60 * 1000;

/**
 * A match or import that stops reporting is failed so another zip can
 * start. Same window as the Goodreads import.
 */
export const LETTERBOXD_RUNNING_STALE_MS = 30 * 60 * 1000;

/** Films handled before the job re-enqueues and yields the queue. */
export const LETTERBOXD_BATCH = 25;

/**
 * Logs one run of the import job saves at most. A film can be in a diary many
 * thousand times, and all other jobs of the queue wait for the run to end.
 */
export const LETTERBOXD_LOGS_PER_RUN = 250;

/** Preview pages. Needs-a-match and matched are each paged. */
export const LETTERBOXD_PAGE = 50;

/** Distinct films in one zip. Above this the upload is refused. */
export const LETTERBOXD_FILM_CAP = 10_000;

/** A claim older than this can be taken by a retried job. */
export const LETTERBOXD_CLAIM_MS = 10 * 60 * 1000;

export type LetterboxdDecisionRecord = {
  decision: LetterboxdDecision;
  titleId: string | null;
  candidateIds: string[];
};

export type LetterboxdExportCounts = {
  watches: number;
  watchedWithoutDate: number;
  ratings: number;
  reviews: number;
  /** Read, but another text has their place. */
  unusedReviews: number;
  likes: number;
  watchlist: number;
  favourites: number;
  ignoredFiles: number;
  unreadableRows: number;
  truncatedReviews: number;
};

export type LetterboxdLogSource = "diary" | "review";

/** One diary or review-only log. Rating is already on the 1–10 scale. */
export type LetterboxdLogDraft = {
  externalId: string;
  watchedOn: string | null;
  rating: number | null;
  rewatch: boolean;
  tags: string[];
  review: string | null;
  source: LetterboxdLogSource;
};

/** Distinct Name + Year from the export, before catalog matching. */
export type LetterboxdFilmDraft = {
  key: string;
  name: string;
  year: number | null;
  filmUri: string | null;
  logs: LetterboxdLogDraft[];
  watchedOnly: boolean;
  shelfRating: number | null;
  liked: boolean;
  watchlist: boolean;
  favouritePosition: number | null;
  /** Its TMDB search failed twice, so "not found" is not known. */
  searchFailed?: boolean;
};

export type LetterboxdDecision =
  "pending" | "matched" | "review" | "not_found" | "skipped";

/** Staged film: the export fields plus the chosen catalog id. */
export type StoredLetterboxdFilm = LetterboxdFilmDraft & {
  decision: LetterboxdDecision;
  titleId: string | null;
  candidateIds: string[];
};

export type LetterboxdCandidate = {
  id: string;
  kind: ScreenKind;
  title: string;
  year: number | null;
  posterUrl: string | null;
  director: string | null;
  runtimeMinutes: number | null;
  episodeCount: number | null;
};

export type LetterboxdPreviewFilm = {
  key: string;
  name: string;
  year: number | null;
  decision: LetterboxdDecision;
  titleId: string | null;
  candidates: LetterboxdCandidate[];
  watches: number;
  hasReview: boolean;
  rating: number | null;
  liked: boolean;
  watchlist: boolean;
  favouritePosition: number | null;
  /** TMDB did not answer: the film was not looked up, rather than not found. */
  searchFailed?: boolean;
  /** Order in the export. The next preview page starts after the last one shown. */
  position: number;
};

export type LetterboxdProgress = {
  phase: "match" | "import";
  total: number;
  done: number;
  cursor: number;
};

export type LetterboxdImportFailure = {
  name: string;
  reason: string;
};

export type LetterboxdImportSummary = {
  added: number;
  already: number;
  skipped: number;
  notFound: number;
  failed: number;
  failures: LetterboxdImportFailure[];
  ignoredFiles: number;
  unreadableRows: number;
  unusedReviews: number;
  truncatedReviews: number;
  error: string | null;
};

export function emptyLetterboxdProgress(
  total: number,
  phase: LetterboxdProgress["phase"] = "match"
): LetterboxdProgress {
  return { phase, total, done: 0, cursor: 0 };
}

export function emptyLetterboxdSummary(
  ignoredFiles: number
): LetterboxdImportSummary {
  return {
    added: 0,
    already: 0,
    skipped: 0,
    notFound: 0,
    failed: 0,
    failures: [],
    ignoredFiles,
    unreadableRows: 0,
    unusedReviews: 0,
    truncatedReviews: 0,
    error: null,
  };
}

export function stageLetterboxdFilm(
  film: LetterboxdFilmDraft
): StoredLetterboxdFilm {
  return {
    ...film,
    decision: "pending",
    titleId: null,
    candidateIds: [],
  };
}

export function presentLetterboxdFilm(
  film: StoredLetterboxdFilm,
  titles: ReadonlyMap<string, LetterboxdCandidate>
): LetterboxdPreviewFilm {
  const candidates = film.candidateIds
    .map((id) => titles.get(id))
    .filter((row): row is LetterboxdCandidate => row != null);
  const chosen = film.titleId ? titles.get(film.titleId) : undefined;
  const shown =
    chosen && !candidates.some((row) => row.id === chosen.id)
      ? [chosen, ...candidates]
      : candidates;
  return {
    key: film.key,
    name: film.name,
    year: film.year,
    decision: film.decision,
    titleId: film.titleId,
    candidates: shown,
    watches: film.logs.filter((log) => log.source === "diary").length,
    hasReview: film.logs.some((log) => log.review != null),
    rating:
      film.shelfRating ??
      film.logs.find((log) => log.rating != null)?.rating ??
      null,
    liked: film.liked,
    watchlist: film.watchlist,
    favouritePosition: film.favouritePosition,
    searchFailed: film.searchFailed === true,
    position: 0,
  };
}

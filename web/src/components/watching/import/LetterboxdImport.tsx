import { useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useState } from "react";
import type { DragEvent, FormEvent } from "react";
import { letterboxdUploadMessage } from "@/lib/watching/letterboxd-file";
import {
  LetterboxdUploadError,
  uploadLetterboxdExport,
} from "@/components/watching/import/letterboxd-upload";
import type {
  LetterboxdCandidate,
  LetterboxdExportCounts,
  LetterboxdImportSummary,
  LetterboxdPreviewFilm,
  LetterboxdProgress,
} from "@/lib/watching/letterboxd-plan";
import "./letterboxd-import.css";

type ImportStatus = {
  id: string;
  status: "matching" | "preview" | "running" | "done" | "failed";
  progress: LetterboxdProgress;
  counts: LetterboxdExportCounts;
  summary: LetterboxdImportSummary | null;
  films: null;
  fileName: string;
  fileBytes: number;
};

type PreviewPage = {
  id: string;
  counts: LetterboxdExportCounts;
  fileName: string;
  fileBytes: number;
  needs: LetterboxdPreviewFilm[];
  matched: LetterboxdPreviewFilm[];
  needsCount: number;
  matchedCount: number;
  importableFilms: number;
  importableWatches: number;
  skipCount: number;
};

type SearchHit = {
  id: string;
  kind: "movie" | "tv";
  title: string;
  year: number | null;
  posterUrl: string | null;
  director?: string | null;
  runtimeMinutes?: number | null;
  episodeCount?: number | null;
};

export type LetterboxdScreen =
  | { phase: "upload"; error?: string | null }
  | {
      phase: "matching" | "running";
      counts: LetterboxdExportCounts;
      progress: LetterboxdProgress;
      fileName: string;
      fileBytes: number;
      error?: string | null;
    }
  | {
      phase: "review";
      counts: LetterboxdExportCounts;
      needs: LetterboxdPreviewFilm[];
      matched: LetterboxdPreviewFilm[];
      needsCount: number;
      matchedCount: number;
      importableFilms: number;
      importableWatches: number;
      skipCount: number;
      fileName: string;
      fileBytes: number;
      error?: string | null;
    }
  | {
      phase: "done";
      summary: LetterboxdImportSummary;
      fileName: string;
      fileBytes: number;
      error?: string | null;
    };

const FOUND: { key: keyof LetterboxdExportCounts; label: string }[] = [
  { key: "watches", label: "Watches" },
  { key: "watchedWithoutDate", label: "Watched without date" },
  { key: "ratings", label: "Ratings" },
  { key: "reviews", label: "Reviews" },
  { key: "likes", label: "Likes" },
  { key: "watchlist", label: "Watchlist" },
  { key: "favourites", label: "Favourites" },
];

const designCounts: LetterboxdExportCounts = {
  watches: 128,
  watchedWithoutDate: 14,
  ratings: 96,
  reviews: 22,
  likes: 40,
  watchlist: 18,
  favourites: 4,
  ignoredFiles: 6,
  unreadableRows: 0,
  unusedReviews: 0,
  truncatedReviews: 0,
};

function candidate(
  id: string,
  title: string,
  year: number,
  kind: "movie" | "tv",
  posterUrl: string,
  director: string | null,
  runtimeMinutes: number | null,
  episodeCount: number | null
): LetterboxdCandidate {
  return {
    id,
    kind,
    title,
    year,
    posterUrl,
    director,
    runtimeMinutes,
    episodeCount,
  };
}

function matchedFilm(
  name: string,
  year: number,
  poster: string,
  tags: Partial<LetterboxdPreviewFilm>
): LetterboxdPreviewFilm {
  return {
    key: name,
    name,
    year,
    decision: "matched",
    titleId: name,
    candidates: [
      candidate(name, name, year, "movie", poster, null, null, null),
    ],
    watches: 1,
    hasReview: false,
    rating: 8,
    liked: false,
    watchlist: false,
    favouritePosition: null,
    position: 0,
    ...tags,
  };
}

const dune1984 = candidate(
  "dune-1984",
  "Dune",
  1984,
  "movie",
  "/assets/sample-sand.svg",
  "David Lynch",
  137,
  null
);
const dune2000 = candidate(
  "dune-2000",
  "Dune",
  2000,
  "tv",
  "/assets/sample-mirage.svg",
  null,
  null,
  3
);

export const letterboxdDesignReview: LetterboxdScreen = {
  phase: "review",
  counts: designCounts,
  fileName: "letterboxd-kamille-2026.zip",
  fileBytes: 412 * 1024,
  needsCount: 2,
  matchedCount: 126,
  importableFilms: 127,
  importableWatches: 129,
  skipCount: 1,
  needs: [
    {
      key: "dune",
      name: "Dune",
      year: 1984,
      decision: "review",
      titleId: "dune-1984",
      candidates: [dune1984, dune2000],
      watches: 1,
      hasReview: true,
      rating: null,
      liked: false,
      watchlist: false,
      favouritePosition: null,
      position: 0,
    },
    {
      key: "harbor",
      name: "Harbor Light",
      year: 2011,
      decision: "skipped",
      titleId: null,
      candidates: [],
      watches: 0,
      hasReview: false,
      rating: null,
      liked: false,
      watchlist: false,
      favouritePosition: null,
      position: 1,
    },
  ],
  matched: [
    matchedFilm("About Time", 2013, "/assets/sample-coast.svg", {
      watches: 2,
      hasReview: true,
      liked: true,
      favouritePosition: 1,
      position: 2,
    }),
    matchedFilm("Parasite", 2019, "/assets/sample-stairs.svg", {
      watches: 2,
      hasReview: true,
      liked: true,
      favouritePosition: 2,
      position: 3,
    }),
    matchedFilm("Spirited Away", 2001, "/assets/sample-lanterns.svg", {
      watches: 2,
      liked: true,
      favouritePosition: 3,
      position: 4,
    }),
    matchedFilm("Memories of Murder", 2003, "/assets/sample-rain.svg", {
      watches: 1,
      hasReview: true,
      liked: true,
      position: 5,
    }),
    matchedFilm("The Karate Kid", 2010, "/assets/sample-summit.svg", {
      watches: 1,
      rating: 8,
      position: 6,
    }),
  ],
};

export const letterboxdDesignUpload: LetterboxdScreen = { phase: "upload" };

export const letterboxdDesignMatching: LetterboxdScreen = {
  phase: "matching",
  counts: designCounts,
  progress: { phase: "match", total: 128, done: 84, cursor: 84 },
  fileName: "letterboxd-kamille-2026.zip",
  fileBytes: 412 * 1024,
};

export const letterboxdDesignDone: LetterboxdScreen = {
  phase: "done",
  fileName: "letterboxd-kamille-2026.zip",
  fileBytes: 412 * 1024,
  summary: {
    added: 86,
    already: 12,
    skipped: 4,
    notFound: 3,
    failed: 1,
    failures: [{ name: "Southwind", reason: "Could not import this film" }],
    ignoredFiles: 6,
    unreadableRows: 0,
    unusedReviews: 0,
    truncatedReviews: 0,
    error: null,
  },
};

export function letterboxdDesignScreen(
  state: "upload" | "matching" | "review" | "done"
): LetterboxdScreen {
  if (state === "upload") {
    return letterboxdDesignUpload;
  }
  if (state === "matching") {
    return letterboxdDesignMatching;
  }
  if (state === "done") {
    return letterboxdDesignDone;
  }
  return letterboxdDesignReview;
}

class WatchingRequestError extends Error {
  readonly status: number;

  constructor(message: string, status = 0) {
    super(message);
    this.name = "WatchingRequestError";
    this.status = status;
  }
}

async function watchingFetch<T>(url: string, init?: RequestInit): Promise<T> {
  const response = await fetch(url, init);
  const tooBig = letterboxdUploadMessage(response.status);
  if (tooBig) {
    throw new WatchingRequestError(tooBig, response.status);
  }
  const body = (await response.json().catch(() => ({}))) as { error?: string };
  if (!response.ok) {
    throw new WatchingRequestError(
      body.error ?? "Request failed",
      response.status
    );
  }
  return body as T;
}

function messageOf(error: unknown, fallback: string): string {
  return error instanceof WatchingRequestError ||
    error instanceof LetterboxdUploadError
    ? error.message
    : fallback;
}

function formatBytes(bytes: number): string {
  if (bytes < 1024) {
    return `${bytes} B`;
  }
  const kb = bytes / 1024;
  if (kb < 1024) {
    return `${Math.round(kb)} KB`;
  }
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function filmCount(count: number): string {
  return count === 1 ? "1 film" : `${count} films`;
}

function watchCount(count: number): string {
  return count === 1 ? "1 watch" : `${count} watches`;
}

function importTags(film: LetterboxdPreviewFilm): string {
  const bits: string[] = [];
  if (film.watches > 0) {
    bits.push(watchCount(film.watches));
  }
  if (film.rating != null) {
    bits.push("rating");
  }
  if (film.hasReview) {
    bits.push("review");
  }
  if (film.liked) {
    bits.push("liked");
  }
  if (film.favouritePosition != null) {
    bits.push("favourite");
  }
  return bits.join(" · ");
}

function candidateSub(row: LetterboxdCandidate): string {
  const bits: string[] = [];
  if (row.year != null) {
    bits.push(String(row.year));
  }
  if (row.kind === "tv" && row.episodeCount) {
    bits.push("Miniseries");
    bits.push(`${row.episodeCount} episodes`);
  } else if (row.director) {
    bits.push(row.director);
  }
  if (row.kind === "movie" && row.runtimeMinutes) {
    bits.push(`${row.runtimeMinutes} min`);
  }
  return bits.join(" · ");
}

/** What was not taken from the file as it is there. */
function fileNotes(
  counts: Pick<
    LetterboxdExportCounts,
    "unreadableRows" | "unusedReviews" | "truncatedReviews"
  >
): string[] {
  const bits: string[] = [];
  if (counts.unreadableRows > 0) {
    bits.push(
      counts.unreadableRows === 1
        ? "1 row could not be read"
        : `${counts.unreadableRows} rows could not be read`
    );
  }
  if (counts.unusedReviews > 0) {
    bits.push(
      counts.unusedReviews === 1
        ? "1 review could not be used"
        : `${counts.unusedReviews} reviews could not be used`
    );
  }
  if (counts.truncatedReviews > 0) {
    bits.push(
      counts.truncatedReviews === 1
        ? "1 review was shortened"
        : `${counts.truncatedReviews} reviews were shortened`
    );
  }
  return bits;
}

function readyNote(counts: LetterboxdExportCounts): string {
  const bits = fileNotes(counts);
  bits.push("Importing the same export again adds nothing twice.");
  return bits.join(". ").replace(/\.\s\./g, ".");
}

function UploadIcon() {
  return (
    <svg
      aria-hidden
      fill="none"
      height="18"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      strokeWidth="1.75"
      viewBox="0 0 24 24"
      width="18"
    >
      <path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4" />
      <polyline points="17 8 12 3 7 8" />
      <line x1="12" x2="12" y1="3" y2="15" />
    </svg>
  );
}

function FileIcon() {
  return (
    <svg
      aria-hidden
      fill="none"
      height="12"
      stroke="currentColor"
      strokeLinecap="round"
      strokeLinejoin="round"
      strokeWidth="1.75"
      viewBox="0 0 24 24"
      width="12"
    >
      <path d="M21 8v13H3V8" />
      <path d="M1 3h22v5H1z" />
      <path d="M10 12h4" />
    </svg>
  );
}

export function LetterboxdImportScreen({
  screen,
  busy = false,
  extra = {},
  searchErrors = {},
  queries = {},
  onFile,
  onCancel,
  onAnother,
  onConfirm,
  onChoose,
  onSkip,
  onUndo,
  onQuery,
  onSearch,
  onShowMore,
  onShowMoreNeeds,
  onRetry,
}: {
  screen: LetterboxdScreen;
  busy?: boolean;
  extra?: Record<string, LetterboxdCandidate[]>;
  /** Why the last search for a film found nothing, by its key. */
  searchErrors?: Record<string, string>;
  queries?: Record<string, string>;
  onFile?: (file: File) => void;
  onCancel?: () => void;
  onAnother?: () => void;
  onConfirm?: () => void;
  onChoose?: (film: LetterboxdPreviewFilm, titleId: string) => void;
  onSkip?: (film: LetterboxdPreviewFilm) => void;
  onUndo?: (film: LetterboxdPreviewFilm) => void;
  onQuery?: (film: LetterboxdPreviewFilm, value: string) => void;
  onSearch?: (film: LetterboxdPreviewFilm) => void;
  onShowMore?: () => void;
  onShowMoreNeeds?: () => void;
  onRetry?: () => void;
}) {
  const file =
    screen.phase === "upload"
      ? null
      : { name: screen.fileName, bytes: screen.fileBytes };
  const subtitle =
    screen.phase === "upload"
      ? "ZIP archive · up to 1 MB"
      : screen.phase === "matching" || screen.phase === "running"
        ? screen.phase === "matching"
          ? "Matching films"
          : "Importing films"
        : screen.phase === "review"
          ? "Review matched films before importing"
          : "Import complete";
  return (
    <div className="letterboxd-import">
      <header className="top-bar">
        <div>
          <div className="page-subtitle">
            <span>{subtitle}</span>
            {file ? (
              <span className="file-chip">
                <FileIcon />
                {file.name} · {formatBytes(file.bytes)}
              </span>
            ) : null}
          </div>
        </div>
        {screen.phase === "review" ? (
          <div className="top-controls">
            <button className="control-btn" onClick={onAnother} type="button">
              Choose another zip
            </button>
          </div>
        ) : null}
      </header>
      {screen.phase === "upload" ? (
        <UploadState busy={busy} onFile={onFile} />
      ) : null}
      {screen.phase === "matching" || screen.phase === "running" ? (
        <ProgressState busy={busy} onCancel={onCancel} screen={screen} />
      ) : null}
      {screen.phase === "review" ? (
        <ReviewState
          busy={busy}
          extra={extra}
          onChoose={onChoose}
          onConfirm={onConfirm}
          onQuery={onQuery}
          onSearch={onSearch}
          onShowMore={onShowMore}
          onShowMoreNeeds={onShowMoreNeeds}
          onSkip={onSkip}
          onUndo={onUndo}
          queries={queries}
          screen={screen}
          searchErrors={searchErrors}
        />
      ) : null}
      {screen.phase === "done" ? (
        <DoneState onAnother={onAnother} summary={screen.summary} />
      ) : null}
      {screen.error ? (
        <p className="error-text">
          {screen.error}{" "}
          {onRetry ? (
            <button className="control-btn" onClick={onRetry} type="button">
              Try again
            </button>
          ) : null}
        </p>
      ) : null}
    </div>
  );
}

function UploadState({
  busy,
  onFile,
}: {
  busy: boolean;
  onFile?: (file: File) => void;
}) {
  function take(file: File | undefined) {
    if (file) {
      onFile?.(file);
    }
  }
  function drop(event: DragEvent<HTMLLabelElement>) {
    event.preventDefault();
    take(event.dataTransfer.files[0]);
  }
  return (
    <div className="upload-grid">
      <label
        className="dropzone"
        onDragOver={(event) => event.preventDefault()}
        onDrop={drop}
      >
        <input
          accept=".zip,application/zip"
          hidden
          onChange={(event) => take(event.target.files?.[0])}
          type="file"
        />
        <div className="dropzone-icon">
          <UploadIcon />
        </div>
        <div className="dropzone-title">
          Drop your Letterboxd .zip file here
        </div>
        <div className="dropzone-hint">
          Accepts the zip archive exported from Letterboxd, up to 1 MB.
        </div>
        <span className="btn-primary" style={{ marginTop: 4 }}>
          {busy ? "Reading…" : "Choose zip"}
        </span>
      </label>
      <div className="upload-info-col">
        <div className="info-panel">
          <div className="info-panel-title">Where to get your export</div>
          <ol className="steps-list">
            <li>
              <span className="step-num">1.</span>
              <span>
                Open Letterboxd and go to <strong>Settings</strong>
              </span>
            </li>
            <li>
              <span className="step-num">2.</span>
              <span>
                Select <strong>Data</strong> in the settings menu
              </span>
            </li>
            <li>
              <span className="step-num">3.</span>
              <span>
                Click <strong>Export your data</strong> to download the zip
              </span>
            </li>
          </ol>
        </div>
        <div className="info-panel">
          <div className="info-panel-title">What gets imported</div>
          <div className="imported-pills">
            <span className="imported-pill">Watches &amp; diary dates</span>
            <span className="imported-pill">Ratings</span>
            <span className="imported-pill">Reviews</span>
            <span className="imported-pill">Likes</span>
            <span className="imported-pill">Watchlist</span>
            <span className="imported-pill">Favourites</span>
          </div>
          <div className="dedupe-note">
            Films are matched by title and year. Importing the same export again
            adds nothing twice.
          </div>
        </div>
      </div>
    </div>
  );
}

function ProgressState({
  screen,
  busy,
  onCancel,
}: {
  screen: Extract<LetterboxdScreen, { phase: "matching" | "running" }>;
  busy: boolean;
  onCancel?: () => void;
}) {
  const total = Math.max(screen.progress.total, 1);
  const width = Math.min(100, (screen.progress.done / total) * 100);
  const matching = screen.phase === "matching";
  return (
    <div className="progress-card">
      <div className="progress-top">
        <div className="progress-heading">
          {matching
            ? "Matching titles and release years against TMDB…"
            : "Importing films onto your shelf…"}
        </div>
        <div className="progress-count">
          {screen.progress.done} of {screen.progress.total} films{" "}
          {matching ? "checked" : "imported"}
        </div>
      </div>
      <div
        aria-valuemax={screen.progress.total}
        aria-valuemin={0}
        aria-valuenow={screen.progress.done}
        className="progress-track"
        role="progressbar"
      >
        <div className="progress-fill" style={{ width: `${width}%` }} />
      </div>
      <div className="progress-foot">
        <span>
          You’ll be able to review any unmatched films before anything is added.
        </span>
        {matching ? (
          <button
            className="control-btn"
            disabled={busy}
            onClick={onCancel}
            type="button"
          >
            Cancel
          </button>
        ) : null}
      </div>
    </div>
  );
}

function ReviewState({
  screen,
  busy,
  extra,
  searchErrors,
  queries,
  onChoose,
  onSkip,
  onUndo,
  onQuery,
  onSearch,
  onShowMore,
  onShowMoreNeeds,
  onConfirm,
}: {
  screen: Extract<LetterboxdScreen, { phase: "review" }>;
  busy: boolean;
  extra: Record<string, LetterboxdCandidate[]>;
  searchErrors: Record<string, string>;
  queries: Record<string, string>;
  onChoose?: (film: LetterboxdPreviewFilm, titleId: string) => void;
  onSkip?: (film: LetterboxdPreviewFilm) => void;
  onUndo?: (film: LetterboxdPreviewFilm) => void;
  onQuery?: (film: LetterboxdPreviewFilm, value: string) => void;
  onSearch?: (film: LetterboxdPreviewFilm) => void;
  onShowMore?: () => void;
  onShowMoreNeeds?: () => void;
  onConfirm?: () => void;
}) {
  const ignored =
    screen.counts.ignoredFiles === 1
      ? "1 file in the zip was ignored"
      : `${screen.counts.ignoredFiles} files in the zip were ignored`;
  return (
    <>
      <section aria-label="Found in export" className="export-summary-card">
        <div className="export-summary-head">
          <div className="export-summary-title">Found in export</div>
          <div className="ignored-note">{ignored}</div>
        </div>
        <div className="found-grid">
          {FOUND.map((item) => (
            <div className="found-stat" key={item.key}>
              <div className="found-num">{screen.counts[item.key]}</div>
              <div className="found-label">{item.label}</div>
            </div>
          ))}
        </div>
      </section>
      <section aria-label="Needs a match" className="section">
        <div className="section-head">
          <h2 className="section-title">
            Needs a match
            <span className="count-pill amber">
              {filmCount(screen.needsCount)}
            </span>
          </h2>
          <span className="section-meta">
            Pick a TMDB title, search, or skip
          </span>
        </div>
        <div className="unmatched-list">
          {screen.needs.map((film) => (
            <NeedCard
              busy={busy}
              extra={extra[film.key] ?? []}
              film={film}
              key={film.key}
              onChoose={onChoose}
              onQuery={onQuery}
              onSearch={onSearch}
              onSkip={onSkip}
              onUndo={onUndo}
              query={queries[film.key]}
              searchError={searchErrors[film.key]}
            />
          ))}
          {screen.needsCount > screen.needs.length ? (
            <div className="more-rows-note">
              Showing {screen.needs.length} of {screen.needsCount} films ·{" "}
              <button onClick={onShowMoreNeeds} type="button">
                Show more
              </button>
            </div>
          ) : null}
        </div>
      </section>
      <section aria-label="Matched films" className="section">
        <div className="section-head">
          <h2 className="section-title">
            Matched
            <span className="count-pill green">
              {filmCount(screen.matchedCount)}
            </span>
          </h2>
          <span className="section-meta">
            Matched by title and year · duplicates are skipped automatically
          </span>
        </div>
        <div className="shelf-list">
          {screen.matched.map((film) => (
            <MatchedRow film={film} key={film.key} />
          ))}
          {screen.matchedCount > screen.matched.length ? (
            <div className="more-rows-note">
              Showing {screen.matched.length} of {screen.matchedCount} matched
              films ·{" "}
              <button onClick={onShowMore} type="button">
                Show more
              </button>
            </div>
          ) : null}
        </div>
      </section>
      <div className="import-action-bar">
        <div className="import-action-copy">
          <div className="import-action-main">
            Ready to import {screen.importableFilms} films and{" "}
            {screen.importableWatches} watches
          </div>
          <div className="import-action-sub">{readyNote(screen.counts)}</div>
        </div>
        <button
          className="btn-primary"
          disabled={busy}
          onClick={onConfirm}
          type="button"
        >
          Import {screen.importableFilms} films, {screen.importableWatches}{" "}
          watches (skip {screen.skipCount})
        </button>
      </div>
    </>
  );
}

function NeedCard({
  film,
  extra,
  query,
  searchError,
  busy,
  onChoose,
  onSkip,
  onUndo,
  onQuery,
  onSearch,
}: {
  film: LetterboxdPreviewFilm;
  extra: LetterboxdCandidate[];
  query: string | undefined;
  searchError: string | undefined;
  busy: boolean;
  onChoose?: (film: LetterboxdPreviewFilm, titleId: string) => void;
  onSkip?: (film: LetterboxdPreviewFilm) => void;
  onUndo?: (film: LetterboxdPreviewFilm) => void;
  onQuery?: (film: LetterboxdPreviewFilm, value: string) => void;
  onSearch?: (film: LetterboxdPreviewFilm) => void;
}) {
  const skipped = film.decision === "skipped";
  const chosen = film.candidates.find((row) => row.id === film.titleId);
  const cards = [
    ...film.candidates,
    ...extra.filter(
      (row) => !film.candidates.some((item) => item.id === row.id)
    ),
  ];
  const meta =
    film.decision === "not_found" && film.candidates.length === 0
      ? film.searchFailed
        ? "TMDB didn't answer. Search for it below."
        : "No automatic match by title and year"
      : importTags(film);
  return (
    <div
      className={`unmatched-card${chosen ? " resolved" : ""}${skipped ? " is-skipped" : ""}`}
    >
      <div className="unmatched-top">
        <div>
          <div className="unmatched-title-row">
            <span className="unmatched-title">{film.name}</span>
            {film.year != null ? (
              <span className="unmatched-year">{film.year}</span>
            ) : null}
            <StatusTag chosen={chosen} film={film} />
          </div>
          <div className="unmatched-meta">{meta}</div>
        </div>
        <button
          className={`btn-ghost-danger${skipped ? " skipped" : ""}`}
          disabled={busy}
          onClick={() => (skipped ? onUndo?.(film) : onSkip?.(film))}
          type="button"
        >
          {skipped ? "Undo" : "Skip"}
        </button>
      </div>
      {cards.length > 0 ? (
        <div className="candidates-grid">
          {cards.map((row) => (
            <button
              className={`candidate-option${row.id === film.titleId ? " selected" : ""}`}
              key={row.id}
              onClick={() => onChoose?.(film, row.id)}
              type="button"
            >
              <div className="candidate-poster">
                {row.posterUrl ? <img alt="" src={row.posterUrl} /> : null}
              </div>
              <div className="candidate-info">
                <div className="candidate-name">
                  <span>{row.title}</span>
                  <span className="type-badge">
                    {row.kind === "tv" ? "Show" : "Film"}
                  </span>
                </div>
                <div className="candidate-sub">{candidateSub(row)}</div>
              </div>
              <div aria-hidden className="candidate-radio" />
            </button>
          ))}
        </div>
      ) : null}
      <form
        className="inline-search-row"
        onSubmit={(event: FormEvent) => {
          event.preventDefault();
          onSearch?.(film);
        }}
      >
        <div className="search-input-wrap">
          <svg
            aria-hidden
            fill="none"
            height="13"
            stroke="currentColor"
            strokeLinecap="round"
            strokeLinejoin="round"
            strokeWidth="1.75"
            viewBox="0 0 24 24"
            width="13"
          >
            <circle cx="11" cy="11" r="8" />
            <line x1="21" x2="16.65" y1="21" y2="16.65" />
          </svg>
          <input
            className="text-input"
            onChange={(event) => onQuery?.(film, event.target.value)}
            placeholder="Search for another title on TMDB..."
            type="text"
            value={query ?? (film.decision === "not_found" ? film.name : "")}
          />
        </div>
        <button className="control-btn" type="submit">
          Search
        </button>
      </form>
      {searchError ? (
        <p className="error-text" role="alert">
          {searchError}
        </p>
      ) : null}
    </div>
  );
}

function StatusTag({
  film,
  chosen,
}: {
  film: LetterboxdPreviewFilm;
  chosen: LetterboxdCandidate | undefined;
}) {
  if (film.decision === "skipped") {
    return <span className="status-tag amber">Will skip</span>;
  }
  if (chosen) {
    return (
      <span className="status-tag blue">
        Matched: {chosen.title}
        {chosen.year != null ? ` (${chosen.year})` : ""}
      </span>
    );
  }
  if (film.decision === "not_found") {
    return film.searchFailed ? (
      <span className="status-tag amber">Couldn't check</span>
    ) : (
      <span className="status-tag red">Not found</span>
    );
  }
  const count = film.candidates.length;
  return (
    <span className="status-tag amber">
      {count === 1 ? "1 candidate" : `${count} candidates`}
    </span>
  );
}

function MatchedRow({ film }: { film: LetterboxdPreviewFilm }) {
  const poster = film.candidates[0]?.posterUrl;
  return (
    <div className="matched-row">
      <div className="row-poster">
        {poster ? <img alt="" src={poster} /> : null}
      </div>
      <div className="row-body">
        <div className="row-title-line">
          <span className="row-title">{film.name}</span>
          {film.year != null ? (
            <span className="row-year">{film.year}</span>
          ) : null}
        </div>
        <div className="row-import-tags">{importTags(film)}</div>
      </div>
      <div className="matched-check">
        <svg
          aria-hidden
          fill="none"
          height="14"
          stroke="currentColor"
          strokeLinecap="round"
          strokeLinejoin="round"
          strokeWidth="2"
          viewBox="0 0 24 24"
          width="14"
        >
          <polyline points="20 6 9 17 4 12" />
        </svg>
        Matched
      </div>
    </div>
  );
}

function DoneState({
  summary,
  onAnother,
}: {
  summary: LetterboxdImportSummary;
  onAnother?: () => void;
}) {
  const tiles = [
    { label: "Added", value: summary.added, tone: "green" },
    { label: "Already imported", value: summary.already, tone: "" },
    { label: "Skipped", value: summary.skipped, tone: "amber" },
    { label: "Not found", value: summary.notFound, tone: "" },
    { label: "Failed", value: summary.failed, tone: "red" },
  ];
  const notes = fileNotes(summary);
  return (
    <>
      <div className="summary-stats-grid">
        {tiles.map((tile) => (
          <div className="summary-stat" key={tile.label}>
            <div className={`summary-stat-num ${tile.tone}`}>{tile.value}</div>
            <div className="summary-stat-label">{tile.label}</div>
          </div>
        ))}
      </div>
      {notes.length > 0 ? (
        <p className="summary-note">{notes.join(". ")}.</p>
      ) : null}
      {summary.failures.length > 0 ? (
        <div className="failed-list">
          {summary.failures.map((failure) => (
            <div className="failed-alert" key={failure.name} role="alert">
              <span>
                <strong>{summary.failed} failed:</strong> “{failure.name}” could
                not be imported.
              </span>
            </div>
          ))}
        </div>
      ) : null}
      <div className="summary-actions">
        <a className="btn-primary" href="/dashboard/movies?section=diary">
          Open diary
        </a>
        <button className="control-btn" onClick={onAnother} type="button">
          Import another export
        </button>
      </div>
    </>
  );
}

function reviewFrom(page: PreviewPage, error: string | null): LetterboxdScreen {
  return {
    phase: "review",
    counts: page.counts,
    needs: page.needs,
    matched: page.matched,
    needsCount: page.needsCount,
    matchedCount: page.matchedCount,
    importableFilms: page.importableFilms,
    importableWatches: page.importableWatches,
    skipCount: page.skipCount,
    fileName: page.fileName,
    fileBytes: page.fileBytes,
    error,
  };
}

function screenFrom(
  body: ImportStatus,
  error: string | null
): LetterboxdScreen {
  if (body.status === "failed") {
    return {
      phase: "upload",
      error:
        body.summary?.error ??
        error ??
        "That import stopped. Upload the zip again.",
    };
  }
  if (body.status === "done" && body.summary) {
    return {
      phase: "done",
      summary: body.summary,
      fileName: body.fileName,
      fileBytes: body.fileBytes,
      error,
    };
  }
  return {
    phase: body.status === "running" ? "running" : "matching",
    counts: body.counts,
    progress: body.progress,
    fileName: body.fileName,
    fileBytes: body.fileBytes,
    error,
  };
}

export function LetterboxdImport({
  fixture,
}: {
  fixture?: LetterboxdScreen;
  embedded?: boolean;
}) {
  const queryClient = useQueryClient();
  const [importId, setImportId] = useState<string | null>(null);
  const [screen, setScreen] = useState<LetterboxdScreen>(
    fixture ?? { phase: "upload" }
  );
  const [busy, setBusy] = useState(false);
  const [queries, setQueries] = useState<Record<string, string>>({});
  const [extra, setExtra] = useState<Record<string, LetterboxdCandidate[]>>({});
  const [searchErrors, setSearchErrors] = useState<Record<string, string>>({});

  const polling =
    !fixture &&
    (screen.phase === "matching" || screen.phase === "running") &&
    importId != null;

  const progress = useQuery({
    queryKey: ["watching", "import", importId],
    enabled: polling,
    queryFn: async () => {
      try {
        return await watchingFetch<ImportStatus>(
          `/api/watching/imports/${importId}`
        );
      } catch (error) {
        if (error instanceof WatchingRequestError && error.status === 404) {
          setImportId(null);
          setScreen({ phase: "upload" });
        }
        throw error;
      }
    },
    refetchInterval: (query) => {
      const status = query.state.data?.status;
      return status === "matching" || status === "running" ? 500 : false;
    },
  });

  useEffect(() => {
    if (fixture || !progress.data || !importId) {
      return;
    }
    if (progress.data.status === "preview") {
      void watchingFetch<PreviewPage>(
        `/api/watching/imports/${importId}?view=films`
      )
        .then((page) => {
          setScreen(reviewFrom(page, null));
        })
        .catch((error: unknown) => {
          setScreen((current) => ({
            ...current,
            error: messageOf(error, "Couldn't load the matches."),
          }));
        });
      return;
    }
    setScreen(screenFrom(progress.data, null));
    if (progress.data.status === "done") {
      void queryClient.invalidateQueries({ queryKey: ["watching"] });
    }
  }, [fixture, progress.data, queryClient, importId]);

  useEffect(() => {
    if (fixture) {
      return;
    }
    let cancel = false;
    void (async () => {
      try {
        const body = await watchingFetch<{ import: ImportStatus | null }>(
          "/api/watching/imports"
        );
        if (cancel || !body.import) {
          return;
        }
        setImportId(body.import.id);
        if (body.import.status === "preview") {
          const page = await watchingFetch<PreviewPage>(
            `/api/watching/imports/${body.import.id}?view=films`
          );
          if (!cancel) {
            setScreen(reviewFrom(page, null));
          }
          return;
        }
        setScreen(screenFrom(body.import, null));
      } catch {
        // A new upload is still offered when this lookup fails.
      }
    })();
    return () => {
      cancel = true;
    };
  }, [fixture]);

  if (fixture) {
    return <LetterboxdImportScreen screen={fixture} />;
  }

  async function upload(file: File) {
    setBusy(true);
    try {
      const next = await uploadLetterboxdExport<ImportStatus>(file);
      setImportId(next.id);
      setScreen(screenFrom(next, null));
    } catch (error) {
      setScreen({
        phase: "upload",
        error: messageOf(error, "Couldn't read that file."),
      });
    } finally {
      setBusy(false);
    }
  }

  async function cancel() {
    if (!importId) {
      return;
    }
    setBusy(true);
    try {
      await watchingFetch(`/api/watching/imports/${importId}`, {
        method: "DELETE",
      });
      setImportId(null);
      setScreen({ phase: "upload" });
    } catch (error) {
      setScreen((current) => ({
        ...current,
        error: messageOf(error, "Couldn't cancel that import."),
      }));
    } finally {
      setBusy(false);
    }
  }

  async function choose(film: LetterboxdPreviewFilm, titleId: string) {
    if (!importId || screen.phase !== "review") {
      return;
    }
    setBusy(true);
    try {
      const next = await watchingFetch<{ film: LetterboxdPreviewFilm }>(
        `/api/watching/imports/${importId}/match`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ key: film.key, titleId }),
        }
      );
      setScreen(replaceFilm(screen, next.film));
    } catch (error) {
      setScreen({
        ...screen,
        error: messageOf(error, "Couldn't save that match."),
      });
    } finally {
      setBusy(false);
    }
  }

  async function skip(film: LetterboxdPreviewFilm) {
    if (!importId || screen.phase !== "review") {
      return;
    }
    setBusy(true);
    try {
      const next = await watchingFetch<{ film: LetterboxdPreviewFilm }>(
        `/api/watching/imports/${importId}/match`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ key: film.key, skip: true }),
        }
      );
      setScreen(replaceFilm(screen, next.film));
    } catch (error) {
      setScreen({
        ...screen,
        error: messageOf(error, "Couldn't skip that film."),
      });
    } finally {
      setBusy(false);
    }
  }

  async function search(film: LetterboxdPreviewFilm) {
    const query = (queries[film.key] ?? film.name).trim();
    if (!query) {
      return;
    }
    const params = new URLSearchParams({ q: query, source: "provider" });
    let found: SearchHit[];
    try {
      const body = await watchingFetch<{ results: SearchHit[] }>(
        `/api/watching/search?${params.toString()}`
      );
      found = body.results;
    } catch (error) {
      // By the film, because the list can be long.
      setSearchErrors((current) => ({
        ...current,
        [film.key]: messageOf(error, "Couldn't search for that film."),
      }));
      return;
    }
    setSearchErrors(({ [film.key]: _, ...others }) => others);
    setExtra((current) => ({
      ...current,
      [film.key]: found.map((hit) => ({
        id: hit.id,
        kind: hit.kind,
        title: hit.title,
        year: hit.year,
        posterUrl: hit.posterUrl,
        director: hit.director ?? null,
        runtimeMinutes: hit.runtimeMinutes ?? null,
        episodeCount: hit.episodeCount ?? null,
      })),
    }));
  }

  async function showMore(section: "needs" | "matched") {
    if (!importId || screen.phase !== "review") {
      return;
    }
    const loaded = section === "needs" ? screen.needs : screen.matched;
    const after = loaded.reduce(
      (max, film) => Math.max(max, film.position),
      -1
    );
    const page = await watchingFetch<PreviewPage>(
      `/api/watching/imports/${importId}?view=films&section=${section}&after=${after}`
    );
    const incoming = section === "needs" ? page.needs : page.matched;
    setScreen({
      ...screen,
      needs:
        section === "needs"
          ? dedupeFilms([...screen.needs, ...incoming])
          : screen.needs,
      matched:
        section === "matched"
          ? dedupeFilms([...screen.matched, ...incoming])
          : screen.matched,
    });
  }

  async function undo(film: LetterboxdPreviewFilm) {
    if (!importId || screen.phase !== "review") {
      return;
    }
    setBusy(true);
    try {
      const next = await watchingFetch<{ film: LetterboxdPreviewFilm }>(
        `/api/watching/imports/${importId}/match`,
        {
          method: "POST",
          headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ key: film.key, undo: true }),
        }
      );
      setScreen(replaceFilm(screen, next.film));
    } catch (error) {
      setScreen({
        ...screen,
        error: messageOf(error, "Couldn't undo that skip."),
      });
    } finally {
      setBusy(false);
    }
  }

  async function retryPreview() {
    if (!importId) {
      return;
    }
    try {
      const page = await watchingFetch<PreviewPage>(
        `/api/watching/imports/${importId}?view=films`
      );
      setScreen(reviewFrom(page, null));
    } catch (error) {
      setScreen((current) => ({
        ...current,
        error: messageOf(error, "Couldn't load the matches."),
      }));
    }
  }

  async function confirm() {
    if (!importId || screen.phase !== "review") {
      return;
    }
    setBusy(true);
    try {
      await watchingFetch(`/api/watching/imports/${importId}/confirm`, {
        method: "POST",
      });
      setScreen({
        phase: "running",
        counts: screen.counts,
        progress: {
          phase: "import",
          total: screen.importableFilms,
          done: 0,
          cursor: 0,
        },
        fileName: screen.fileName,
        fileBytes: screen.fileBytes,
      });
    } catch (error) {
      setScreen({
        ...screen,
        error: messageOf(error, "Couldn't start the import."),
      });
    } finally {
      setBusy(false);
    }
  }

  return (
    <LetterboxdImportScreen
      busy={busy}
      extra={extra}
      onAnother={() => {
        setImportId(null);
        setScreen({ phase: "upload" });
      }}
      onCancel={() => {
        void cancel();
      }}
      onChoose={(film, titleId) => {
        void choose(film, titleId);
      }}
      onConfirm={() => {
        void confirm();
      }}
      onFile={(file) => {
        void upload(file);
      }}
      onQuery={(film, value) => {
        setQueries((current) => ({ ...current, [film.key]: value }));
      }}
      onSearch={(film) => {
        void search(film);
      }}
      onRetry={() => {
        void retryPreview();
      }}
      onShowMore={() => {
        void showMore("matched");
      }}
      onShowMoreNeeds={() => {
        void showMore("needs");
      }}
      onSkip={(film) => {
        void skip(film);
      }}
      onUndo={(film) => {
        void undo(film);
      }}
      queries={queries}
      screen={screen}
      searchErrors={searchErrors}
    />
  );
}

function dedupeFilms(films: LetterboxdPreviewFilm[]): LetterboxdPreviewFilm[] {
  const seen = new Set<string>();
  const unique: LetterboxdPreviewFilm[] = [];
  for (const film of films) {
    if (seen.has(film.key)) {
      continue;
    }
    seen.add(film.key);
    unique.push(film);
  }
  return unique;
}

function willImport(film: LetterboxdPreviewFilm): boolean {
  return film.decision !== "skipped" && film.titleId != null;
}

function replaceFilm(
  current: Extract<LetterboxdScreen, { phase: "review" }>,
  film: LetterboxdPreviewFilm
): LetterboxdScreen {
  const previous = current.needs.find((item) => item.key === film.key);
  const before = previous ? willImport(previous) : false;
  const after = willImport(film);
  const kept = { ...film, position: previous?.position ?? film.position };
  return {
    ...current,
    needs: current.needs.map((item) => (item.key === film.key ? kept : item)),
    importableFilms:
      current.importableFilms + (after ? 1 : 0) - (before ? 1 : 0),
    importableWatches:
      current.importableWatches +
      (after ? film.watches : 0) -
      (before ? (previous?.watches ?? 0) : 0),
    skipCount: current.skipCount + (before ? 1 : 0) - (after ? 1 : 0),
  };
}

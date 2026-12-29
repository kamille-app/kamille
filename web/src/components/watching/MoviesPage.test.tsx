import {
  focusManager,
  QueryClient,
  QueryClientProvider,
} from "@tanstack/react-query";
import {
  cleanup,
  configure,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { pickDate, shownDay } from "@/components/date-time/pick-date.testing";
import { designMoviesPreview } from "@/components/watching/model";
import { toast, Toaster } from "sonner";
import { CONFLICT_NOTICE } from "@/components/watching/show-session";
import { MoviesPage } from "@/components/watching/MoviesPage";
import { localCalendarDay } from "@/lib/datetime";
import { MoviesRouteView } from "@/components/watching/MoviesRouteView";
import { validateMoviesSearch } from "@/routes/dashboard/movies";
import type {
  CatalogSummary,
  TitleDetail,
  WatchEntry,
  WatchEpisode,
  WatchLog,
  WatchSeason,
  WatchingStats,
} from "./model";

// The page reads "today" in the runtime's zone. A test can pin that zone
// here, so the evening edge holds wherever the tests run.
const clock = vi.hoisted(() => ({ zone: undefined as string | undefined }));

vi.mock("@/lib/datetime", async (importOriginal) => {
  const actual = await importOriginal<typeof import("@/lib/datetime")>();
  return {
    ...actual,
    localCalendarDay: (at?: Date, timeZone?: string) =>
      actual.localCalendarDay(at, timeZone ?? clock.zone),
  };
});

configure({
  getElementError: (message) =>
    new Error((message ?? "not found").split("\n")[0] ?? "not found"),
});

const PARASITE = "20000000-0000-4000-8000-000000000002";
const PARASITE_LOG = "30000000-0000-4000-8000-000000000002";
const ANNIE = "20000000-0000-4000-8000-000000000009";
const DUNE = "10000000-0000-4000-8000-000000000099";
const DUNE_ENTRY = "20000000-0000-4000-8000-000000000099";

type Call = {
  url: string;
  method: string;
  body: Record<string, unknown> | null;
  keepalive: boolean;
};

function id(n: number, group: number): string {
  return `${String(group).padStart(8, "0")}-0000-4000-8000-${String(n).padStart(12, "0")}`;
}

function summary(
  n: number,
  title: string,
  year: number,
  director: string
): { summary: CatalogSummary; detail: TitleDetail } {
  const base: CatalogSummary = {
    id: id(n, 1),
    kind: "movie",
    tmdbId: n,
    imdbId: null,
    title,
    originalTitle: title,
    year,
    releaseDate: null,
    overview: null,
    posterPath: null,
    backdropPath: null,
    posterUrl: null,
    backdropUrl: null,
    director,
    runtimeMinutes: 120,
    genres: [{ id: n, name: "Drama" }],
    detailFetched: true,
    detailsExpired: false,
  };
  return {
    summary: base,
    detail: {
      ...base,
      credits: [{ id: n, name: director }],
    },
  };
}

function entryOf(
  n: number,
  title: CatalogSummary,
  status: string,
  extras: Partial<WatchEntry> = {}
): WatchEntry {
  return {
    id: id(n, 2),
    kind: "movie",
    status,
    rating: 10,
    visibility: "private",
    liked: false,
    favouritePosition: null,
    importSource: null,
    version: 1,
    title,
    lastWatchedOn: null,
    logCount: 0,
    ...extras,
  };
}

function logOf(
  n: number,
  entryId: string,
  title: CatalogSummary,
  watchedOn: string,
  extras: Partial<WatchLog> = {}
): WatchLog {
  return {
    id: id(n, 3),
    entryId,
    watchedOn,
    loggedAt: `${watchedOn}T12:00:00.000Z`,
    rating: 10,
    rewatch: false,
    review: null,
    tags: [],
    version: 1,
    title,
    ...extras,
  };
}

function episodesForMark(
  seasons: WatchSeason[],
  body: Record<string, unknown> | null
): WatchEpisode[] {
  const aired = (episode: WatchEpisode) => episode.aired;
  if (typeof body?.episodeId === "string") {
    return seasons
      .flatMap((season) => season.episodes)
      .filter((episode) => episode.id === body.episodeId);
  }
  if (typeof body?.seasonNumber === "number") {
    return (
      seasons.find((season) => season.seasonNumber === body.seasonNumber)
        ?.episodes ?? []
    ).filter(aired);
  }
  const upTo = body?.upTo as
    { seasonNumber?: number; episodeNumber?: number } | undefined;
  if (
    !upTo ||
    typeof upTo.seasonNumber !== "number" ||
    typeof upTo.episodeNumber !== "number"
  ) {
    return [];
  }
  const seasonLimit = upTo.seasonNumber;
  const episodeLimit = upTo.episodeNumber;
  return seasons.flatMap((season) => {
    if (seasonLimit === 0) {
      if (season.seasonNumber !== 0) {
        return [];
      }
      return season.episodes.filter(
        (episode) => episode.episodeNumber <= episodeLimit && aired(episode)
      );
    }
    if (season.seasonNumber === 0 || season.seasonNumber > seasonLimit) {
      return [];
    }
    return season.episodes.filter((episode) => {
      if (!aired(episode)) {
        return false;
      }
      if (season.seasonNumber < seasonLimit) {
        return true;
      }
      return episode.episodeNumber <= episodeLimit;
    });
  });
}

function statsOf(): WatchingStats {
  return {
    year: 2026,
    filmsWatched: 24,
    minutesWatched: 11160,
    hoursWatched: 186,
    averageRating: 9,
    ratingCount: 5,
    distribution: {
      1: 0,
      2: 0,
      3: 0,
      4: 0,
      5: 0,
      6: 1,
      7: 0,
      8: 1,
      9: 1,
      10: 2,
    },
  };
}

function json(body: unknown, status = 200) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { "Content-Type": "application/json" },
  });
}

/** Answers "When did you watch these?" with one of its rows. */
function answerWhen(row: string) {
  const question = screen.getByRole("dialog", {
    name: "When did you watch these?",
  });
  // The calendar's own "Today, …" day comes after the row.
  fireEvent.click(
    within(question).getAllByRole("button", {
      name: new RegExp(`^${row}`),
    })[0]!
  );
}

describe("Movies page", () => {
  let calls: Call[];
  let entries: WatchEntry[];
  let logs: WatchLog[];
  let details: Record<string, TitleDetail>;
  let creditsResponse: ((url: string) => Response) | undefined;
  let searchStatus: number;
  let searchBody:
    { results: CatalogSummary[]; source?: string } | { error: string };
  let conflict: boolean;
  let holdPatches: number;
  let entryPatchDown: boolean;
  /** The connection drops before the answer, after or before the save. */
  let entryPatchLost: "saved" | "not saved" | null;
  let entryReadDown: boolean;
  let logPostLost: boolean;
  let releasePatch: (() => void) | null;
  let reviewConflictOnce: boolean;
  let seasonsByEntry: Record<string, WatchSeason[]>;
  let episodeStatus: number;
  let episodeError: string;
  let staleEntryOnce: WatchEntry | null;
  let holdEpisodeReads: number;
  let releaseEpisodeRead: (() => void) | null;
  let holdEpisodePosts: number;
  let episodePostReleases: (() => void)[];
  let failRatings: number;
  let holdRatingPuts: number;
  let ratingPutReleases: (() => void)[];
  let ratingConflictOnce: boolean;
  let staleDiaryOnce: boolean;

  beforeEach(() => {
    calls = [];
    creditsResponse = undefined;
    conflict = false;
    holdPatches = 0;
    entryPatchDown = false;
    entryPatchLost = null;
    entryReadDown = false;
    logPostLost = false;
    releasePatch = null;
    reviewConflictOnce = false;
    seasonsByEntry = {};
    episodeStatus = 200;
    episodeError = "Could not mark that episode";
    staleEntryOnce = null;
    holdEpisodeReads = 0;
    releaseEpisodeRead = null;
    holdEpisodePosts = 0;
    episodePostReleases = [];
    failRatings = 0;
    holdRatingPuts = 0;
    ratingPutReleases = [];
    ratingConflictOnce = false;
    staleDiaryOnce = false;
    focusManager.setFocused(true);
    searchStatus = 200;
    const about = summary(1, "About Time", 2013, "Richard Curtis");
    const parasite = summary(2, "Parasite", 2019, "Bong Joon-ho");
    const spirited = summary(3, "Spirited Away", 2001, "Hayao Miyazaki");
    const memories = summary(4, "Memories of Murder", 2003, "Bong Joon-ho");
    const mother = summary(8, "Mother", 2009, "Bong Joon-ho");
    const karate = summary(5, "The Karate Kid", 2010, "Harald Zwart");
    const annie = summary(9, "Annie Hall", 1977, "Woody Allen");
    details = {
      [about.summary.id]: about.detail,
      [parasite.summary.id]: parasite.detail,
      [spirited.summary.id]: spirited.detail,
      [memories.summary.id]: memories.detail,
      [mother.summary.id]: mother.detail,
      [karate.summary.id]: karate.detail,
      [annie.summary.id]: annie.detail,
    };
    entries = [
      entryOf(1, about.summary, "watched", {
        rating: 6,
        liked: true,
        favouritePosition: 1,
        lastWatchedOn: "2025-12-24",
        logCount: 1,
        version: 2,
      }),
      entryOf(2, parasite.summary, "watched", {
        id: PARASITE,
        rating: 10,
        liked: true,
        favouritePosition: 2,
        lastWatchedOn: "2025-11-08",
        logCount: 2,
        version: 4,
      }),
      entryOf(3, spirited.summary, "watched", {
        favouritePosition: 3,
        lastWatchedOn: "2025-10-31",
        logCount: 1,
      }),
      entryOf(4, memories.summary, "watched", {
        rating: 9,
        favouritePosition: 4,
        lastWatchedOn: "2025-09-20",
        logCount: 1,
      }),
      entryOf(8, mother.summary, "watched", {
        rating: 8,
        lastWatchedOn: "2025-05-30",
        logCount: 1,
      }),
      entryOf(5, karate.summary, "watched", {
        rating: null,
        lastWatchedOn: null,
        logCount: 0,
      }),
      entryOf(9, annie.summary, "watchlist", {
        id: ANNIE,
        rating: null,
        version: 3,
      }),
    ];
    logs = [
      logOf(1, id(1, 2), about.summary, "2025-12-24", {
        rating: 6,
        rewatch: true,
        review: "A warm film.",
      }),
      logOf(2, PARASITE, parasite.summary, "2025-11-08", {
        id: PARASITE_LOG,
        rating: 10,
        rewatch: true,
        review: "Still hits.",
        tags: ["masterpiece"],
        version: 5,
      }),
      logOf(20, PARASITE, parasite.summary, "2020-02-14", {
        id: "30000000-0000-4000-8000-000000000020",
        loggedAt: "2020-02-14T12:00:00.000Z",
        rewatch: false,
        review: null,
      }),
      logOf(3, id(3, 2), spirited.summary, "2025-10-31", { rewatch: true }),
      logOf(4, id(4, 2), memories.summary, "2025-09-20", { rating: 9 }),
      logOf(8, id(8, 2), mother.summary, "2025-05-30", { rating: 8 }),
    ];
    searchBody = {
      results: [
        {
          ...about.summary,
          id: DUNE,
          tmdbId: 99,
          title: "Dune",
          year: 2021,
        },
      ],
    };
    vi.stubGlobal(
      "fetch",
      vi.fn(async (input: RequestInfo | URL, init?: RequestInit) => {
        const url = String(input);
        const method = init?.method ?? "GET";
        const body =
          typeof init?.body === "string"
            ? (JSON.parse(init.body) as Record<string, unknown>)
            : null;
        calls.push({
          url,
          method,
          body,
          keepalive: init?.keepalive === true,
        });
        const path = url.split("?")[0] ?? url;
        if (url.includes("/api/watching/search")) {
          return json(searchBody, searchStatus);
        }
        if (url.startsWith("/api/watching/movies/")) {
          return (
            creditsResponse?.(url) ??
            json({ complete: true, directors: [], actors: [] })
          );
        }
        if (url.includes("/api/watching/titles/")) {
          const titleId = url.split("/").pop()?.split("?")[0] ?? "";
          const title = details[titleId];
          if (!title) {
            return json({ error: "not found" }, 404);
          }
          return json({ title });
        }
        if (url.endsWith("/api/watching/stats")) {
          return json(statsOf());
        }
        if (url.endsWith("/api/watching/diary")) {
          const payload = structuredClone(logs);
          if (staleDiaryOnce) {
            staleDiaryOnce = false;
            for (const log of payload) {
              log.version = Math.max(0, log.version - 1);
              log.review = "Old note.";
            }
          }
          return json({ logs: payload });
        }
        if (method === "GET" && url.includes("/api/watching/entries?")) {
          return json({ entries: structuredClone(entries) });
        }
        if (method === "POST" && url.endsWith("/api/watching/logs")) {
          if (logPostLost) {
            throw new TypeError("Failed to fetch");
          }
          const titleId = String(body?.titleId ?? "");
          let entry = entries.find((item) => item.title.id === titleId);
          if (!entry) {
            const hit =
              "results" in searchBody
                ? searchBody.results.find((item) => item.id === titleId)
                : undefined;
            const title =
              hit ?? summary(99, "Dune", 2021, "Denis Villeneuve").summary;
            entry = entryOf(99, { ...title, id: titleId }, "watched", {
              id: DUNE_ENTRY,
              rating: null,
              version: 1,
              logCount: 0,
            });
            entries.unshift(entry);
          }
          if (
            body?.expectedVersion != null &&
            body.expectedVersion !== entry.version
          ) {
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          const created = logOf(50, entry.id, entry.title, "2026-12-13", {
            id: "30000000-0000-4000-8000-000000000050",
            watchedOn:
              body?.watchedOn === null ? null : String(body?.watchedOn ?? ""),
            rating: typeof body?.rating === "number" ? body.rating : null,
            rewatch: body?.rewatch === true,
            review: typeof body?.review === "string" ? body.review : null,
            tags: Array.isArray(body?.tags) ? (body.tags as string[]) : [],
            loggedAt: "2026-12-13T15:00:00.000Z",
            target:
              body?.target === "season" || body?.target === "show"
                ? body.target
                : null,
            seasonNumber:
              typeof body?.seasonNumber === "number" ? body.seasonNumber : null,
          });
          logs.unshift(created);
          if (entry.kind !== "tv") {
            entry.status = "watched";
            entry.version += 1;
            entry.rating = created.rating ?? entry.rating;
          }
          entry.logCount += 1;
          entry.lastWatchedOn = created.watchedOn;
          return json({ log: created, entry: structuredClone(entry) }, 201);
        }
        if (method === "POST" && url.endsWith("/api/watching/entries")) {
          const created = entryOf(
            99,
            searchBody && "results" in searchBody
              ? searchBody.results[0]!
              : summary(99, "Dune", 2021, "Denis Villeneuve").summary,
            "watched",
            {
              id: DUNE_ENTRY,
              title: {
                ...("results" in searchBody
                  ? searchBody.results[0]!
                  : summary(99, "Dune", 2021, "Denis Villeneuve").summary),
                id: DUNE,
              },
              rating: null,
              status: String(body?.status ?? "watchlist"),
              version: 1,
            }
          );
          created.kind = created.title.kind;
          entries.unshift(created);
          return json({ entry: created }, 201);
        }
        const logCreate = path.match(
          /\/api\/watching\/entries\/([^/]+)\/logs$/
        );
        if (method === "POST" && logCreate) {
          const entry = entries.find((item) => item.id === logCreate[1]);
          if (!entry) {
            return json({ error: "not found" }, 404);
          }
          if (conflict || body?.expectedVersion !== entry.version) {
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          const created = logOf(50, entry.id, entry.title, "2026-12-13", {
            id: "30000000-0000-4000-8000-000000000050",
            watchedOn:
              body?.watchedOn === null ? null : String(body?.watchedOn ?? ""),
            rating: typeof body?.rating === "number" ? body.rating : null,
            rewatch: body?.rewatch === true,
            review: typeof body?.review === "string" ? body.review : null,
            tags: Array.isArray(body?.tags) ? (body.tags as string[]) : [],
            loggedAt: "2026-12-13T15:00:00.000Z",
          });
          logs.unshift(created);
          entry.status = "watched";
          entry.logCount += 1;
          entry.version += 1;
          entry.rating = created.rating;
          entry.lastWatchedOn = created.watchedOn;
          return json({ log: created, entry: structuredClone(entry) }, 201);
        }
        const entryPatch = path.match(/\/api\/watching\/entries\/([^/]+)$/);
        if (method === "PATCH" && entryPatch) {
          const entry = entries.find((item) => item.id === entryPatch[1]);
          if (!entry) {
            return json({ error: "not found" }, 404);
          }
          if (entryPatchLost) {
            if (entryPatchLost === "saved") {
              entry.rating = (body?.rating ?? null) as number | null;
              entry.version += 1;
            }
            throw new TypeError("Failed to fetch");
          }
          if (entryPatchDown) {
            return json({ error: "Kamille is down" }, 503);
          }
          if (holdPatches > 0) {
            holdPatches -= 1;
            await new Promise<void>((resolve) => {
              releasePatch = resolve;
            });
          }
          if (conflict || body?.expectedVersion !== entry.version) {
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          if ("rating" in (body ?? {})) {
            entry.rating = (body?.rating ?? null) as number | null;
          }
          if (typeof body?.liked === "boolean") {
            entry.liked = body.liked;
          }
          if (typeof body?.visibility === "string") {
            entry.visibility = body.visibility as WatchEntry["visibility"];
          }
          if (typeof body?.status === "string") {
            entry.status = body.status;
          }
          if (
            entry.kind === "movie" &&
            entry.status === "watchlist" &&
            ((typeof body?.rating === "number" && body.rating != null) ||
              body?.liked === true)
          ) {
            entry.status = "watched";
          }
          entry.version += 1;
          return json({ entry: structuredClone(entry) });
        }
        if (method === "GET" && entryPatch) {
          if (entryReadDown) {
            throw new TypeError("Failed to fetch");
          }
          if (staleEntryOnce && staleEntryOnce.id === entryPatch[1]) {
            const stale = staleEntryOnce;
            staleEntryOnce = null;
            return json({ entry: structuredClone(stale) });
          }
          const entry = entries.find((item) => item.id === entryPatch[1]);
          if (!entry) {
            return json({ error: "not found" }, 404);
          }
          return json({ entry: structuredClone(entry) });
        }
        if (method === "DELETE" && entryPatch) {
          const version = new URL(url, "http://local").searchParams.get(
            "version"
          );
          const entry = entries.find((item) => item.id === entryPatch[1]);
          if (!entry || String(entry.version) !== version) {
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          entries = entries.filter((item) => item.id !== entry.id);
          logs = logs.filter((item) => item.entryId !== entry.id);
          return json({ deleted: true });
        }
        const logPatch = path.match(/\/api\/watching\/logs\/([^/]+)$/);
        if (method === "PATCH" && logPatch) {
          const log = logs.find((item) => item.id === logPatch[1]);
          if (!log) {
            return json({ error: "not found" }, 404);
          }
          if (reviewConflictOnce && "review" in (body ?? {})) {
            reviewConflictOnce = false;
            log.version += 1;
            log.review = "Server copy";
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          if (body?.expectedVersion !== log.version) {
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          if ("watchedOn" in (body ?? {})) {
            log.watchedOn =
              body?.watchedOn == null ? null : String(body?.watchedOn);
          }
          if ("rating" in (body ?? {})) {
            log.rating = (body?.rating ?? null) as number | null;
          }
          if (typeof body?.rewatch === "boolean") {
            log.rewatch = body.rewatch;
          }
          if ("review" in (body ?? {})) {
            log.review = body?.review == null ? null : String(body.review);
          }
          if (Array.isArray(body?.tags)) {
            log.tags = body.tags as string[];
          }
          log.version += 1;
          return json({ log: structuredClone(log) });
        }
        if (method === "DELETE" && logPatch) {
          logs = logs.filter((item) => item.id !== logPatch[1]);
          return json({ deleted: true });
        }
        if (method === "PUT" && url.endsWith("/api/watching/favourites")) {
          return json({ entries: structuredClone(entries) });
        }
        const episodesPath = path.match(
          /\/api\/watching\/entries\/([^/]+)\/episodes$/
        );
        if (episodesPath) {
          const entryId = episodesPath[1] ?? "";
          const entry = entries.find((item) => item.id === entryId);
          if (!entry) {
            return json({ error: "not found" }, 404);
          }
          if (method === "GET") {
            const seasons = structuredClone(seasonsByEntry[entryId] ?? []);
            if (holdEpisodeReads > 0) {
              holdEpisodeReads -= 1;
              await new Promise<void>((resolve, reject) => {
                const onAbort = () => {
                  releaseEpisodeRead = null;
                  reject(
                    new DOMException("The operation was aborted.", "AbortError")
                  );
                };
                if (init?.signal?.aborted) {
                  onAbort();
                  return;
                }
                init?.signal?.addEventListener("abort", onAbort, {
                  once: true,
                });
                releaseEpisodeRead = () => {
                  init?.signal?.removeEventListener("abort", onAbort);
                  releaseEpisodeRead = null;
                  resolve();
                };
              });
            }
            return json({ seasons });
          }
          if (method === "POST") {
            if (holdEpisodePosts > 0) {
              holdEpisodePosts -= 1;
              await new Promise<void>((resolve) => {
                episodePostReleases.push(resolve);
              });
            }
            if (episodeStatus !== 200) {
              return json({ error: episodeError }, episodeStatus);
            }
            if (body?.expectedVersion !== entry.version) {
              return json(
                {
                  error:
                    "This changed since you loaded it. Refresh and try again.",
                },
                409
              );
            }
            const list = seasonsByEntry[entryId] ?? [];
            // Like the server: the day the page sent, else the UTC day.
            const today =
              typeof body?.watchedOn === "string"
                ? body.watchedOn
                : new Date().toISOString().slice(0, 10);
            const targets = episodesForMark(list, body);
            for (const episode of targets) {
              if (!episode.aired) {
                continue;
              }
              episode.watched = body?.watched !== false;
              episode.watchedOn =
                episode.watched && episode.watchedOn == null
                  ? today
                  : episode.watched
                    ? episode.watchedOn
                    : null;
            }
            const single = list
              .flatMap((season) => season.episodes)
              .find((episode) => episode.id === body?.episodeId);
            if (
              single &&
              body?.episodeId &&
              body.watched !== false &&
              !single.aired
            ) {
              return json({ error: "That episode has not aired yet" }, 400);
            }
            if (body?.episodeId && single) {
              single.watched = body.watched !== false;
              single.watchedOn = single.watched
                ? (single.watchedOn ?? today)
                : null;
            }
            entry.version += 1;
            const aired = list
              .filter((season) => season.seasonNumber !== 0)
              .flatMap((season) => season.episodes)
              .filter((episode) => episode.aired);
            const unwatched = aired.find((episode) => !episode.watched);
            entry.progress = {
              watched: aired.filter((episode) => episode.watched).length,
              aired: aired.length,
              seasons: list
                .filter((season) => season.seasonNumber !== 0)
                .map((season) => {
                  const seasonAired = season.episodes.filter(
                    (episode) => episode.aired
                  );
                  return {
                    seasonNumber: season.seasonNumber,
                    watched: seasonAired.filter((episode) => episode.watched)
                      .length,
                    aired: seasonAired.length,
                  };
                }),
            };
            entry.nextEpisode = unwatched
              ? {
                  id: unwatched.id,
                  seasonNumber:
                    list.find((season) =>
                      season.episodes.some(
                        (episode) => episode.id === unwatched.id
                      )
                    )?.seasonNumber ?? 1,
                  episodeNumber: unwatched.episodeNumber,
                  name: unwatched.name,
                  airDate: unwatched.airDate,
                }
              : null;
            if (
              entry.status === "watchlist" &&
              list.some((season) =>
                season.episodes.some((episode) => episode.watched)
              )
            ) {
              entry.status = "watching";
            }
            if (!unwatched && aired.length > 0 && entry.status !== "dropped") {
              entry.status = "finished";
            }
            return json({ entry: structuredClone(entry) });
          }
        }
        const seasonRating = path.match(
          /\/api\/watching\/entries\/([^/]+)\/seasons\/(\d+)\/rating$/
        );
        if (method === "PUT" && seasonRating) {
          const entry = entries.find((item) => item.id === seasonRating[1]);
          if (!entry) {
            return json({ error: "not found" }, 404);
          }
          const seasonNumber = Number(seasonRating[2]);
          if (holdRatingPuts > 0) {
            holdRatingPuts -= 1;
            await new Promise<void>((resolve) => {
              ratingPutReleases.push(resolve);
            });
          }
          if (ratingConflictOnce) {
            ratingConflictOnce = false;
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          if (failRatings > 0) {
            failRatings -= 1;
            return json({ error: "Could not save the season rating." }, 500);
          }
          const current = (entry.seasonRatings ?? []).find(
            (rating) => rating.seasonNumber === seasonNumber
          );
          if (
            body?.expectedVersion != null &&
            body.expectedVersion !== current?.version
          ) {
            return json(
              {
                error:
                  "This changed since you loaded it. Refresh and try again.",
              },
              409
            );
          }
          if (body?.rating == null) {
            entry.seasonRatings = (entry.seasonRatings ?? []).filter(
              (rating) => rating.seasonNumber !== seasonNumber
            );
            const stored = seasonsByEntry[entry.id]?.find(
              (season) => season.seasonNumber === seasonNumber
            );
            if (stored) {
              stored.rating = null;
              stored.ratingVersion = null;
            }
            return json({ rating: null });
          }
          const next = {
            seasonNumber,
            rating: Number(body?.rating),
            version: (current?.version ?? 0) + 1,
          };
          entry.seasonRatings = [
            ...(entry.seasonRatings ?? []).filter(
              (rating) => rating.seasonNumber !== seasonNumber
            ),
            next,
          ];
          const stored = seasonsByEntry[entry.id]?.find(
            (season) => season.seasonNumber === seasonNumber
          );
          if (stored) {
            stored.rating = next.rating;
            stored.ratingVersion = next.version;
          }
          return json({ rating: next });
        }
        return json({ error: "not found" }, 404);
      })
    );
  });

  afterEach(() => {
    toast.dismiss();
    cleanup();
    vi.unstubAllGlobals();
  });

  function renderPage(
    section:
      | "diary"
      | "watched"
      | "watchlist"
      | "tv-watching"
      | "tv-finished"
      | "tv-watchlist"
      | "import" = "diary",
    options: { entry?: string; detail?: boolean } = {}
  ) {
    const navigate = vi.fn();
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false, refetchOnWindowFocus: false },
      },
    });
    const view = render(
      <QueryClientProvider client={client}>
        <MoviesRouteView
          detailFromRoute={options.detail}
          entry={options.entry}
          onNavigate={navigate}
          section={section}
        />
      </QueryClientProvider>
    );
    return { navigate, ...view };
  }

  function stubNarrow() {
    vi.stubGlobal("matchMedia", (query: string) => ({
      matches: query.includes("max-width"),
      media: query,
      addEventListener: () => undefined,
      removeEventListener: () => undefined,
      dispatchEvent: () => false,
      onchange: null,
    }));
  }

  async function selectedTitle(): Promise<HTMLElement> {
    const panel = await screen.findByRole("complementary", {
      name: "Selected title details",
    });
    return panel;
  }

  it("shows section counts, stats, and leaves TV for later", async () => {
    renderPage();
    expect(
      await screen.findByRole("button", { name: "Diary & Overview 6" })
    ).toHaveAttribute("aria-current", "page");
    expect(screen.getByRole("button", { name: "Watched 6" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Watchlist 1" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Watching 0" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Finished 0" })).toBeEnabled();
    expect(screen.getByRole("button", { name: "Watchlist 0" })).toBeEnabled();
    const stats = screen.getByRole("region", { name: "Watching stats" });
    expect(within(stats).getByText("24")).toBeTruthy();
    expect(within(stats).getByText("186h")).toBeTruthy();
    expect(within(stats).getByText("4.5")).toBeTruthy();
    const diary = screen.getByRole("region", { name: "Film diary" });
    expect(within(diary).getByText("6 entries")).toBeTruthy();
    expect(within(diary).getAllByText("Feb 14, 2020").length).toBeGreaterThan(
      0
    );
    expect(
      (await within(diary).findAllByText("2019 · Bong Joon-ho")).length
    ).toBeGreaterThan(0);
    expect(
      calls.some((call) => call.url.includes("/api/watching/titles/"))
    ).toBe(false);
    expect(
      screen.getByText(
        "This product uses the TMDB API but is not endorsed or certified by TMDB."
      )
    ).toBeTruthy();
    expect(validateMoviesSearch({ section: "watched" })).toEqual({
      section: "watched",
    });
    expect(validateMoviesSearch({ section: "nope" })).toEqual({});
    expect(
      validateMoviesSearch({
        section: "diary",
        detail: "open",
        entry: PARASITE,
      })
    ).toEqual({
      section: "diary",
      detail: "open",
      entry: PARASITE,
    });
    expect(validateMoviesSearch({ section: "tv-watching" })).toEqual({
      section: "tv-watching",
    });
    expect(
      validateMoviesSearch({
        section: "diary",
        entry: "not-an-entry",
        detail: "open",
      })
    ).toEqual({ section: "diary", detail: "open" });
    expect(validateMoviesSearch({ entry: 4 })).toEqual({});
  });

  const creditsPath = `/api/watching/movies/${id(2, 1)}/credits`;
  const cast = {
    complete: true,
    directors: [{ id: 10, name: "Bong Joon-ho", role: "director" }],
    actors: [
      { id: 11, name: "Reese Lee", role: "actor", character: "Alex" },
      { id: 12, name: "Sam Taylor", role: "actor", character: "Jo" },
      { id: 13, name: "Chris Quinn", role: "actor", character: "Morgan" },
    ],
  };

  it("links a director to their filmography and opens an existing shelf movie without writing", async () => {
    stubNarrow();
    creditsResponse = (url) =>
      url === creditsPath + "/10"
        ? json({
            complete: true,
            movies: [
              { title: details[id(4, 1)], directing: true, acting: false },
              {
                title: details[id(9, 1)],
                directing: true,
                acting: true,
                character: "Narrator",
              },
            ],
          })
        : json(cast);
    renderPage("diary", { entry: PARASITE, detail: true });
    const panel = within(await selectedTitle());
    const director = await panel.findByRole("button", { name: "Bong Joon-ho" });
    expect(
      calls
        .filter((call) => call.url.includes("/credits"))
        .map((call) => call.url)
    ).toEqual([creditsPath]);
    fireEvent.click(director);
    const dialog = within(
      await screen.findByRole("dialog", { name: "Bong Joon-ho" })
    );
    expect(await dialog.findByText("Director · Narrator")).toBeVisible();
    expect(dialog.getByText("Watchlist")).toBeVisible();
    fireEvent.click(
      dialog.getByRole("button", { name: /Memories of Murder.*Watched/ })
    );
    expect(
      (await panel.findAllByText("Memories of Murder")).length
    ).toBeGreaterThan(0);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(calls.every((call) => call.method === "GET")).toBe(true);
  });

  it("resolves a legacy full cast only on demand, filters a long filmography and passes a new movie to the log form", async () => {
    stubNarrow();
    creditsResponse = (url) => {
      if (url === creditsPath)
        return json({ complete: false, directors: [], actors: [] });
      if (url === creditsPath + "?sync=1") return json(cast);
      return json({
        complete: true,
        movies: Array.from({ length: 42 }, (_, i) => ({
          title: summary(100 + i, "Movie " + i, 2010, "Director").summary,
          acting: true,
          directing: false,
          character: "Guest",
        })),
      });
    };
    renderPage("diary", { entry: PARASITE, detail: true });
    const panel = within(await selectedTitle());
    const load = await panel.findByRole("button", { name: "Cast & directors" });
    expect(calls.some((call) => call.url.includes("?sync"))).toBe(false);
    fireEvent.click(load);
    const castDialog = within(
      await screen.findByRole("dialog", { name: "Cast & directors" })
    );
    fireEvent.click(
      await castDialog.findByRole("button", { name: /Chris Quinn.*Morgan/ })
    );
    const films = within(
      await screen.findByRole("dialog", { name: "Chris Quinn" })
    );
    const input = await films.findByRole("searchbox", {
      name: "Filter movies",
    });
    expect(films.queryByText("Movie 41")).toBeNull();
    fireEvent.click(films.getByRole("button", { name: "Show more movies" }));
    expect(films.getByText("Movie 41")).toBeVisible();
    fireEvent.change(input, { target: { value: "movie 41" } });
    expect(films.queryByText("Movie 1")).toBeNull();
    fireEvent.click(films.getByRole("button", { name: /Movie 41/ }));
    const log = within(
      await screen.findByRole("dialog", { name: "Log a watch" })
    );
    expect(log.getByText(/Movie 41/)).toBeVisible();
    expect(log.getByRole("button", { name: "Add to watchlist" })).toBeEnabled();
    expect(
      calls.some(
        (call) => call.url.includes("/search") || call.method !== "GET"
      )
    ).toBe(false);
    expect(
      calls
        .filter((call) => call.url.includes("/credits"))
        .map((call) => call.url)
    ).toEqual([creditsPath, creditsPath + "?sync=1", creditsPath + "/13"]);
  });

  it("handles partial filmography results, returning to the full cast, retries and empty credits", async () => {
    stubNarrow();
    let attempts = 0;
    creditsResponse = (url) => {
      if (url === creditsPath) return json(cast);
      if (url === creditsPath + "/11" && !attempts++)
        return json({
          complete: false,
          movies: [
            { title: details[id(4, 1)], acting: true, character: "Alex" },
          ],
        });
      return json({ complete: true, movies: [] });
    };
    renderPage("diary", { entry: PARASITE, detail: true });
    const panel = within(await selectedTitle());
    fireEvent.click(await panel.findByRole("button", { name: "Reese Lee" }));
    const films = within(
      await screen.findByRole("dialog", { name: "Reese Lee" })
    );
    expect(await films.findByText(/already in Kamille/)).toBeVisible();
    expect(films.getByText("Memories of Murder")).toBeVisible();
    fireEvent.click(films.getByRole("button", { name: "Try again" }));
    expect(await films.findByText("No other movies listed.")).toBeVisible();
    fireEvent.click(films.getByRole("button", { name: "Cast & directors" }));
    const list = within(
      await screen.findByRole("dialog", { name: "Cast & directors" })
    );
    fireEvent.click(list.getByRole("button", { name: /Reese Lee.*Alex/ }));
    expect(await films.findByText("No other movies listed.")).toBeVisible();
    expect(attempts).toBe(2);
    fireEvent.click(films.getByRole("button", { name: "Close" }));
    expect(
      await panel.findByRole("button", { name: "Full cast (3)" })
    ).toBeVisible();
    expect(calls.some((call) => call.url.includes("?sync"))).toBe(false);
  });

  it("avoids looking up movie credits behind a closed mobile inspector", async () => {
    stubNarrow();
    renderPage("diary");
    expect(
      (await within(await selectedTitle()).findAllByText("About Time")).length
    ).toBeTruthy();
    expect(calls.some((call) => call.url.includes("/credits"))).toBe(false);
  });

  it("opens the addressed film and show without saving", async () => {
    const film = renderPage("diary", { entry: PARASITE, detail: true });
    expect(
      (await within(await selectedTitle()).findAllByText("Parasite")).length
    ).toBeGreaterThan(0);
    expect(calls.some((call) => call.method !== "GET")).toBe(false);
    film.unmount();

    entries.push(
      tvEntry(30, "Severance", "watching"),
      tvEntry(31, "The Bear", "watching")
    );
    renderPage("tv-watching", { entry: id(31, 2), detail: true });
    expect(
      (await within(await selectedTitle()).findAllByText("The Bear")).length
    ).toBeGreaterThan(0);
    expect(calls.some((call) => call.method !== "GET")).toBe(false);
  });

  it("opens the addressed film on a phone width", async () => {
    stubNarrow();
    const { container } = renderPage("diary", {
      entry: PARASITE,
      detail: true,
    });
    expect(
      (await within(await selectedTitle()).findAllByText("Parasite")).length
    ).toBeGreaterThan(0);
    await waitFor(() => {
      expect(container.querySelector("[data-detail-open]")).not.toBeNull();
    });
    expect(calls.some((call) => call.method !== "GET")).toBe(false);
  });

  it("lands on the normal page when the addressed title is gone", async () => {
    stubNarrow();
    const { container } = renderPage("diary", {
      entry: "aaaaaaaa-aaaa-4aaa-8aaa-aaaaaaaaaaaa",
      detail: true,
    });
    expect(
      (await within(await selectedTitle()).findAllByText("About Time")).length
    ).toBeGreaterThan(0);
    expect(container.querySelector("[data-detail-open]")).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull();
    expect(calls.some((call) => call.method !== "GET")).toBe(false);
  });

  async function openFilm(regionName: string, title: string) {
    const region = await screen.findByRole("region", { name: regionName });
    const labels = await within(region).findAllByText(title);
    const button = labels[0]?.closest("button");
    if (!button) {
      throw new Error(`No button for ${title}`);
    }
    fireEvent.click(button);
  }

  async function openParasite() {
    await openFilm("Film diary", "Parasite");
    expect(await screen.findByText("5.0 / 5")).toBeTruthy();
  }

  it("sorts the diary by rating and then by title", async () => {
    renderPage();
    const diary = await screen.findByRole("region", { name: "Film diary" });
    expect(
      (await within(diary).findAllByText("About Time")).length
    ).toBeGreaterThan(0);
    const titles = () =>
      within(diary)
        .getAllByRole("button")
        .map((button) => button.textContent ?? "");
    expect(titles()[0]).toContain("About Time");
    fireEvent.click(screen.getByRole("button", { name: "By date watched" }));
    expect(titles()[0]).toContain("Parasite");
    fireEvent.click(screen.getByRole("button", { name: "By rating" }));
    expect(titles()[0]).toContain("About Time");
    expect(screen.getByRole("button", { name: "By title" })).toBeTruthy();
  });

  it("keeps a watched film with no diary entry on the watched grid", async () => {
    const { navigate, unmount } = renderPage();
    fireEvent.click(await screen.findByRole("button", { name: "Watched 6" }));
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/movies",
      search: { section: "watched" },
    });
    unmount();
    renderPage("watched");
    const grid = await screen.findByRole("region", { name: "Watched films" });
    expect(
      (await within(grid).findAllByText("The Karate Kid")).length
    ).toBeGreaterThan(0);
    expect(screen.queryByRole("region", { name: "Film diary" })).toBeNull();
  });

  it("offers TMDB from a local result and can retry an outage", async () => {
    if (!("results" in searchBody)) throw new Error("no search fixture");
    searchBody.source = "local";
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    const input = screen.getByLabelText("Film (TMDB catalog)");
    fireEvent.change(input, { target: { value: "Dune" } });
    const expand = await screen.findByRole("button", { name: "Search TMDB" });
    searchBody.source = "fallback";
    fireEvent.click(expand);
    const retry = await screen.findByRole("button", { name: "Retry TMDB" });
    searchBody.source = "provider";
    fireEvent.click(retry);
    await waitFor(() =>
      expect(
        calls.filter((call) =>
          call.url.endsWith("q=Dune&kind=movie&source=provider")
        )
      ).toHaveLength(2)
    );
    fireEvent.change(input, { target: { value: "Sea" } });
    await waitFor(() =>
      expect(calls.some((call) => call.url.endsWith("q=Sea&kind=movie"))).toBe(
        true
      )
    );
  });

  it("picks the date watched inside the log dialog", async () => {
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.change(screen.getByLabelText("Film (TMDB catalog)"), {
      target: { value: "Dune" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /Dune/ }));
    const dialog = screen.getByRole("dialog", { name: "Log a watch" });
    const field = within(dialog).getByLabelText("Date watched");
    const unknown = within(dialog).getByRole("checkbox", {
      name: "I don't remember the date",
    });
    fireEvent.click(unknown);
    expect(field).toBeDisabled();
    expect(shownDay(field)).toBe("");
    fireEvent.click(unknown);
    expect(field).not.toBeDisabled();

    pickDate(field, "2/29/2024");
    // The picker closed; the log dialog it opened from did not.
    expect(screen.getByRole("dialog", { name: "Log a watch" })).toBe(dialog);
    expect(screen.queryByRole("dialog", { name: "Date watched" })).toBeNull();
    expect(shownDay(field)).toBe("2024-02-29");
    expect(
      calls.some(
        (call) =>
          call.method === "POST" && call.url.endsWith("/api/watching/logs")
      )
    ).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Save watch" }));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "POST" && call.url.endsWith("/api/watching/logs")
        )?.body
      ).toMatchObject({ titleId: DUNE, watchedOn: "2024-02-29" });
    });
  });

  it("logs a catalog film that is not on the shelf yet", async () => {
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.change(screen.getByLabelText("Film (TMDB catalog)"), {
      target: { value: "Dune" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /Dune/ }));
    fireEvent.change(screen.getByLabelText("Review & notes"), {
      target: { value: "Sand." },
    });
    fireEvent.change(screen.getByLabelText("Tags"), {
      target: { value: "epic, desert" },
    });
    const dialog = screen.getByRole("dialog");
    expect(
      within(dialog).getByRole("checkbox", { name: "Like" })
    ).not.toBeChecked();
    expect(
      within(dialog).getByRole("checkbox", {
        name: "I don't remember the date",
      })
    ).not.toBeChecked();
    expect(within(dialog).queryByText("4.5")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Save watch" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" && call.url.endsWith("/api/watching/logs")
        )
      ).toBe(true);
    });
    const logged = calls.find(
      (call) =>
        call.method === "POST" && call.url.endsWith("/api/watching/logs")
    );
    expect(logged?.body).toMatchObject({
      titleId: DUNE,
      rating: null,
      rewatch: false,
      review: "Sand.",
      tags: ["epic", "desert"],
    });
    expect(logged?.body?.expectedVersion).toBeUndefined();
    expect(logged?.body?.watchedOn).toEqual(expect.any(String));
    expect(
      calls.some(
        (call) =>
          call.method === "POST" && call.url.endsWith("/api/watching/entries")
      )
    ).toBe(false);
  });

  it("saves a rating and a like with the entry version", async () => {
    renderPage();
    await openParasite();
    fireEvent.click(screen.getByRole("button", { name: "Rate 4 stars" }));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" &&
            call.url === `/api/watching/entries/${PARASITE}`
        )?.body
      ).toEqual({ rating: 8, expectedVersion: 4 });
    });
    fireEvent.click(screen.getByRole("button", { name: "Liked" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" &&
            call.url === `/api/watching/entries/${PARASITE}` &&
            call.body?.liked === false
        )
      ).toBe(true);
    });
  });

  it("shares a film with friends and keeps it private by default", async () => {
    renderPage();
    await openParasite();
    const sharing = within(screen.getByTestId("watch-sharing"));
    const onlyMe = sharing.getByRole("radio", { name: "Only me" });
    expect(onlyMe.getAttribute("aria-checked")).toBe("true");
    expect(sharing.queryByRole("radio", { name: "Everyone" })).toBeNull();
    expect(sharing.getByText(/Only you see your watches/)).toBeTruthy();
    fireEvent.click(sharing.getByRole("radio", { name: "Friends" }));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" &&
            call.url === `/api/watching/entries/${PARASITE}`
        )?.body
      ).toEqual({ visibility: "followers", expectedVersion: 4 });
    });
    await waitFor(() => {
      expect(
        sharing
          .getByRole("radio", { name: "Friends" })
          .getAttribute("aria-checked")
      ).toBe("true");
    });
    expect(
      sharing.getByText(/see your watches of this film in their Feed/)
    ).toBeTruthy();
    // A rating after the sharing change uses the new version.
    fireEvent.click(screen.getByRole("button", { name: "Rate 4 stars" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" &&
            call.url === `/api/watching/entries/${PARASITE}` &&
            call.body?.rating === 8 &&
            call.body?.expectedVersion === 5
        )
      ).toBe(true);
    });
  });

  it("shares a show through the show's save queue", async () => {
    const entry = tvEntry(139, "Shared Show", "watching", { version: 2 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(139, 1, [episodeRow(139, 1, "Pilot")]),
    ];
    renderPage("tv-watching");
    const block = await screen.findByTestId("watch-sharing");
    fireEvent.click(within(block).getByRole("radio", { name: "Friends" }));
    await waitFor(() => {
      const patches = calls.filter(
        (call) =>
          call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
      );
      expect(patches.map((call) => call.body)).toEqual([
        { visibility: "followers", expectedVersion: 2 },
      ]);
    });
    await waitFor(() => {
      expect(
        within(block)
          .getByRole("radio", { name: "Friends" })
          .getAttribute("aria-checked")
      ).toBe("true");
    });
  });

  it("hides sharing for a title still on the watchlist", async () => {
    const entry = tvEntry(140, "Later Show", "watchlist", { version: 1 });
    entries.push(entry);
    renderPage("tv-watchlist", { entry: entry.id, detail: true });
    await screen.findByRole("button", { name: "Remove from shelf" });
    expect(screen.queryByTestId("watch-sharing")).toBeNull();
  });

  it("edits and removes a diary log", async () => {
    renderPage();
    await openParasite();
    fireEvent.click(screen.getByRole("button", { name: "Edit Nov 8, 2025" }));
    const watched = screen.getByRole("button", { name: /^Date watched/ });
    expect(shownDay(watched)).toBe("2025-11-08");
    // Escape closes the picker alone, not the panel the diary sits in.
    fireEvent.click(watched);
    const picker = screen.getByRole("dialog", { name: "Date watched" });
    expect(
      within(picker).queryByRole("button", { name: "No date" })
    ).toBeNull();
    fireEvent.keyDown(
      within(picker).getByRole("textbox", { name: "Type a date" }),
      { key: "Escape" }
    );
    expect(screen.queryByRole("dialog", { name: "Date watched" })).toBeNull();
    expect(screen.getByRole("button", { name: /^Date watched/ })).toBe(watched);
    pickDate(watched, "11/9/2025");
    expect(shownDay(watched)).toBe("2025-11-09");
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" &&
            call.url === `/api/watching/logs/${PARASITE_LOG}`
        )?.body
      ).toMatchObject({
        watchedOn: "2025-11-09",
        rating: 10,
        rewatch: true,
        tags: ["masterpiece"],
        expectedVersion: 5,
      });
    });
    fireEvent.click(
      screen.getByRole("button", { name: "Remove Feb 14, 2020" })
    );
    const dialog = await screen.findByRole("dialog");
    fireEvent.click(within(dialog).getByRole("button", { name: "Remove" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "DELETE" &&
            call.url.includes(
              "/api/watching/logs/30000000-0000-4000-8000-000000000020?version=1"
            )
        )
      ).toBe(true);
    });
  });

  it("stops a fifth favourite", async () => {
    renderPage();
    await openFilm("Film diary", "Mother");
    const favourite = screen.getByRole("button", { name: "Favourite" });
    expect(favourite).toBeDisabled();
    expect(favourite).toHaveAttribute(
      "title",
      "You can favourite at most four films"
    );
    expect(
      calls.some((call) => call.url.endsWith("/api/watching/favourites"))
    ).toBe(false);
  });

  it("logs a watchlist film as watched", async () => {
    renderPage("watchlist");
    const panel = await screen.findByRole("complementary", {
      name: "Selected title details",
    });
    expect(
      (await within(panel).findAllByText("Annie Hall")).length
    ).toBeGreaterThan(0);
    expect(within(panel).queryByText("Watch history")).toBeNull();
    expect(within(panel).getByText("Rating (Half stars)")).toBeTruthy();
    fireEvent.click(
      within(panel).getByRole("button", { name: "I watched this" })
    );
    expect(screen.getByRole("checkbox", { name: "Rewatch" })).not.toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Save watch" }));
    await waitFor(() => {
      const logged = calls.find(
        (call) =>
          call.method === "POST" && call.url.endsWith("/api/watching/logs")
      );
      expect(logged?.body).toMatchObject({
        titleId: id(9, 1),
        rewatch: false,
        rating: null,
        expectedVersion: 3,
      });
    });
    expect(
      calls.some(
        (call) =>
          call.method === "POST" && call.url.endsWith("/api/watching/entries")
      )
    ).toBe(false);
  });

  it("reloads the film when a save conflicts", async () => {
    conflict = true;
    renderPage();
    await openParasite();
    fireEvent.click(screen.getByRole("button", { name: "Rate 4 stars" }));
    expect(
      await screen.findByText(
        "This changed since you loaded it. Refresh and try again."
      )
    ).toBeTruthy();
    expect(screen.getByText("5.0 / 5")).toBeTruthy();
    expect(
      calls.some(
        (call) =>
          call.method === "GET" &&
          call.url.endsWith(`/api/watching/entries/${PARASITE}`)
      )
    ).toBe(true);
  });

  it("says when TMDB search is not configured and keeps the shelf", async () => {
    searchStatus = 503;
    searchBody = { error: "TMDB is not configured" };
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.change(screen.getByLabelText("Film (TMDB catalog)"), {
      target: { value: "Dune" },
    });
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "TMDB is not configured"
    );
    expect(
      screen.getByRole("region", { hidden: true, name: "Film diary" })
    ).toBeTruthy();
  });

  it("renders the approved fixture without calling the network", () => {
    const fetchMock = vi.fn();
    vi.stubGlobal("fetch", fetchMock);
    const client = new QueryClient();
    render(
      <QueryClientProvider client={client}>
        <MoviesPage
          onSectionChange={() => undefined}
          preview={designMoviesPreview}
          section="diary"
        />
      </QueryClientProvider>
    );
    expect(screen.getByRole("heading", { name: "Movies & TV" })).toBeTruthy();
    expect(screen.getByText("9 entries")).toBeTruthy();
    expect(screen.getAllByText("Feb 14, 2020").length).toBeGreaterThan(0);
    expect(screen.getByText("24")).toBeTruthy();
    expect(screen.getAllByText("Parasite").length).toBeGreaterThan(0);
    expect(fetchMock).not.toHaveBeenCalled();
  });

  it("opens the details panel only when a title is picked, and closes it", () => {
    vi.stubGlobal("fetch", vi.fn());
    const client = new QueryClient();
    const { container } = render(
      <QueryClientProvider client={client}>
        <MoviesPage
          onSectionChange={() => undefined}
          preview={designMoviesPreview}
          section="diary"
        />
      </QueryClientProvider>
    );
    const page = container.firstElementChild as HTMLElement;
    // The first film is selected for the desktop panel, but on a phone the
    // panel stays closed until the person picks one.
    expect(page.hasAttribute("data-detail-open")).toBe(false);
    const diary = screen.getByRole("region", { name: "Film diary" });
    fireEvent.click(within(diary).getAllByRole("button")[0] as HTMLElement);
    expect(page.hasAttribute("data-detail-open")).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    expect(page.hasAttribute("data-detail-open")).toBe(false);
    fireEvent.click(within(diary).getAllByRole("button")[0] as HTMLElement);
    fireEvent.keyDown(
      screen.getByRole("complementary", { name: "Selected title details" }),
      { key: "Escape" }
    );
    expect(page.hasAttribute("data-detail-open")).toBe(false);
  });

  it("saves a review that is still waiting when another film is selected", async () => {
    renderPage();
    await openParasite();
    fireEvent.change(screen.getByPlaceholderText("Add your review..."), {
      target: { value: "Kept." },
    });
    await openFilm("Film diary", "Mother");
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" &&
            call.url === `/api/watching/logs/${PARASITE_LOG}`
        )?.body
      ).toMatchObject({ review: "Kept.", expectedVersion: 5 });
    });
  });

  it("says that a film's review was lost when another film is open, and sends it again", async () => {
    render(<Toaster />);
    renderPage();
    await openParasite();
    const real = globalThis.fetch;
    let down = true;
    vi.stubGlobal("fetch", async (input: string, init?: RequestInit) =>
      down && init?.method === "PATCH"
        ? json({ error: "Kamille is offline" }, 503)
        : real(input, init)
    );
    fireEvent.change(screen.getByPlaceholderText("Add your review..."), {
      target: { value: "Kept." },
    });
    await openFilm("Film diary", "Mother");
    expect(
      await screen.findByText("Your changes to Parasite weren't saved")
    ).toBeTruthy();
    const sent = () =>
      calls.filter(
        (call) => call.method === "PATCH" && call.body?.review === "Kept."
      );
    expect(sent()).toEqual([]);

    down = false;
    fireEvent.click(screen.getByRole("button", { name: "Try again" }));
    await waitFor(() => expect(sent()).toHaveLength(1));
    expect(sent()[0]?.url).toBe(`/api/watching/logs/${PARASITE_LOG}`);
  });

  it("queues a like behind a rating that is still in flight", async () => {
    holdPatches = 1;
    renderPage();
    await openParasite();
    fireEvent.click(screen.getByRole("button", { name: "Rate 4 stars" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" &&
            call.url === `/api/watching/entries/${PARASITE}`
        )
      ).toBe(true);
    });
    fireEvent.click(screen.getByRole("button", { name: "Liked" }));
    releasePatch?.();
    await waitFor(() => {
      const patches = calls.filter(
        (call) =>
          call.method === "PATCH" &&
          call.url === `/api/watching/entries/${PARASITE}`
      );
      expect(patches.map((call) => call.body?.expectedVersion)).toEqual([4, 5]);
    });
    expect(screen.getByText("4.0 / 5")).toBeTruthy();
    expect(screen.getByRole("button", { name: "Like" })).toBeTruthy();
  });

  it("shows and saves the review when the watched section is opened directly", async () => {
    renderPage("watched");
    expect(await screen.findByDisplayValue("A warm film.")).toBeTruthy();
    fireEvent.change(screen.getByDisplayValue("A warm film."), {
      target: { value: "Still warm." },
    });
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" &&
            call.url.endsWith(`/api/watching/logs/${id(1, 3)}`)
        )?.body
      ).toMatchObject({ review: "Still warm." });
    });
  });

  it("leaves a liked film liked when the log dialog does not change Like", async () => {
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    const film = entries.find((entry) => entry.id === PARASITE);
    searchBody = { results: film ? [film.title] : [] };
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.change(screen.getByLabelText("Film (TMDB catalog)"), {
      target: { value: "Parasite" },
    });
    const logDialog = await screen.findByRole("dialog");
    fireEvent.click(
      await within(logDialog).findByRole("button", { name: /Parasite/ })
    );
    expect(screen.getByRole("checkbox", { name: "Like" })).toBeChecked();
    fireEvent.click(screen.getByRole("button", { name: "Save watch" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" && call.url.endsWith("/api/watching/logs")
        )
      ).toBe(true);
    });
    expect(
      calls.some(
        (call) => call.method === "PATCH" && call.body?.liked === false
      )
    ).toBe(false);
  });

  it("does not offer to watchlist a film that is already watched", async () => {
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    const film = entries.find((entry) => entry.title.title === "About Time");
    searchBody = { results: film ? [film.title] : [] };
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.change(screen.getByLabelText("Film (TMDB catalog)"), {
      target: { value: "About" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /About Time/ }));
    expect(screen.getByText(/Already on your shelf: Watched/)).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Add to watchlist" })
    ).toBeDisabled();
  });

  it("retargets the review when its watch is removed", async () => {
    renderPage();
    await openParasite();
    expect(screen.getByDisplayValue("Still hits.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Remove Nov 8, 2025" }));
    fireEvent.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "Remove",
      })
    );
    await waitFor(() => {
      expect(screen.queryByDisplayValue("Still hits.")).toBeNull();
    });
    fireEvent.change(screen.getByPlaceholderText("Add your review..."), {
      target: { value: "The earlier one." },
    });
    await waitFor(() => {
      const saved = calls.find(
        (call) =>
          call.method === "PATCH" &&
          call.url.includes(
            "/api/watching/logs/30000000-0000-4000-8000-000000000020"
          )
      );
      expect(saved?.body).toMatchObject({ review: "The earlier one." });
    });
  });

  it("saves the next review edit after a conflict reloads the watch", async () => {
    reviewConflictOnce = true;
    renderPage();
    await openParasite();
    fireEvent.change(screen.getByDisplayValue("Still hits."), {
      target: { value: "Race." },
    });
    expect(
      await screen.findByText(
        "This changed since you loaded it. Refresh and try again."
      )
    ).toBeTruthy();
    expect(await screen.findByDisplayValue("Server copy")).toBeTruthy();
    fireEvent.change(screen.getByDisplayValue("Server copy"), {
      target: { value: "After." },
    });
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" &&
            call.url === `/api/watching/logs/${PARASITE_LOG}` &&
            call.body?.review === "After."
        )?.body?.expectedVersion
      ).toBe(6);
    });
  });

  it("loads detail once for a film added from search", async () => {
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    searchBody = {
      results: [
        {
          ...summary(99, "Dune", 2021, "Denis Villeneuve").summary,
          id: DUNE,
          detailFetched: false,
          director: null,
          runtimeMinutes: null,
          genres: [],
        },
      ],
    };
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.change(screen.getByLabelText("Film (TMDB catalog)"), {
      target: { value: "Dune" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /Dune/ }));
    fireEvent.click(screen.getByRole("button", { name: "Save watch" }));
    await waitFor(() => {
      const detailCalls = calls.filter((call) =>
        call.url.includes(`/api/watching/titles/${DUNE}`)
      );
      expect(detailCalls).toHaveLength(1);
    });
  });

  it("removes a film with the version from a rating that just saved", async () => {
    renderPage();
    await openParasite();
    fireEvent.click(screen.getByRole("button", { name: "Rate 4 stars" }));
    fireEvent.click(screen.getByRole("button", { name: "Remove from shelf" }));
    fireEvent.click(
      within(await screen.findByRole("dialog")).getByRole("button", {
        name: "Remove",
      })
    );
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "DELETE" &&
            call.url.includes(`/api/watching/entries/${PARASITE}?version=5`)
        )
      ).toBe(true);
    });
  });

  it("closes the log dialog on Escape and returns focus", async () => {
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    const opener = screen.getAllByRole("button", { name: "Log a watch" })[0]!;
    opener.focus();
    fireEvent.click(opener);
    const dialog = await screen.findByRole("dialog");
    fireEvent.keyDown(dialog, { key: "Escape" });
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(document.activeElement).toBe(opener);
  });

  it("sends like with the log in one request", async () => {
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.change(screen.getByLabelText("Film (TMDB catalog)"), {
      target: { value: "Dune" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /Dune/ }));
    fireEvent.click(screen.getByRole("checkbox", { name: "Like" }));
    fireEvent.click(screen.getByRole("button", { name: "Save watch" }));
    await waitFor(() => {
      const posts = calls.filter(
        (call) =>
          call.method === "POST" && call.url.endsWith("/api/watching/logs")
      );
      expect(posts).toHaveLength(1);
      expect(posts[0]?.body?.liked).toBe(true);
    });
    expect(calls.some((call) => call.method === "PATCH")).toBe(false);
  });

  it("follows a watchlist film when a rating marks it watched", async () => {
    const { navigate } = renderPage("watchlist");
    fireEvent.click(
      await screen.findByRole("button", { name: "Rate 4 stars" })
    );
    await waitFor(() => {
      expect(navigate).toHaveBeenCalledWith({
        to: "/dashboard/movies",
        search: { section: "watched" },
      });
    });
    expect(
      calls.find(
        (call) =>
          call.method === "PATCH" && call.url.endsWith(`/entries/${ANNIE}`)
      )?.body
    ).toMatchObject({ rating: 8, expectedVersion: 3 });
  });

  it("shows watching rows for the normal, caught-up, and future episode", async () => {
    const normal = tvEntry(30, "Severance", "watching", {
      progress: {
        watched: 6,
        aired: 9,
        seasons: [{ seasonNumber: 2, watched: 6, aired: 9 }],
      },
      nextEpisode: {
        id: id(307, 5),
        seasonNumber: 2,
        episodeNumber: 7,
        name: "Episode 7",
        airDate: "2024-02-01",
      },
    });
    const caught = tvEntry(31, "The Bear", "watching", {
      progress: {
        watched: 8,
        aired: 8,
        seasons: [{ seasonNumber: 1, watched: 8, aired: 8 }],
      },
      nextEpisode: null,
    });
    const future = tvEntry(32, "Andor", "watching", {
      progress: {
        watched: 6,
        aired: 6,
        seasons: [
          { seasonNumber: 2, watched: 6, aired: 6 },
          { seasonNumber: 3, watched: 0, aired: 0 },
        ],
      },
      nextEpisode: null,
      upcomingEpisode: {
        seasonNumber: 2,
        episodeNumber: 7,
        airDate: "2099-03-14",
      },
    });
    entries.push(normal, caught, future);
    renderPage("tv-watching");
    expect(await screen.findByText("Season 2 · Ep 6 of 9")).toBeTruthy();
    expect(screen.getByText("Up next S2E7")).toBeTruthy();
    expect(screen.getByText("Caught up")).toBeTruthy();
    expect(screen.getByText("Next S2E7 · Mar 14")).toBeTruthy();
    expect(screen.getByText("Season 2 · Ep 6 of 6")).toBeTruthy();
    expect(screen.queryByText("Season 3 · Ep 0 of 0")).toBeNull();
    expect(screen.getByRole("button", { name: "Watching 3" })).toBeTruthy();
  });

  it("sends five episode marks in order and rolls one back", async () => {
    const episodes = [1, 2, 3, 4, 5, 6].map((number) =>
      episodeRow(40, number, number === 6 ? "Extra" : `Part ${number}`)
    );
    const entry = tvEntry(40, "Severance", "watching", {
      version: 1,
      nextEpisode: {
        id: episodes[0]!.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Part 1",
        airDate: "2024-01-01",
      },
      progress: {
        watched: 0,
        aired: 5,
        seasons: [{ seasonNumber: 1, watched: 0, aired: 6 }],
      },
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(40, 1, episodes)];
    renderPage("tv-watching");
    for (const number of [1, 2, 3, 4, 5]) {
      fireEvent.click(
        await screen.findByRole("checkbox", { name: `Part ${number}` })
      );
    }
    await waitFor(() => {
      const marks = calls.filter(
        (call) =>
          call.method === "POST" &&
          call.url.endsWith(`/entries/${entry.id}/episodes`)
      );
      expect(marks.map((call) => call.body?.expectedVersion)).toEqual([
        1, 2, 3, 4, 5,
      ]);
    });
    expect(episodes.slice(0, 5).every((episode) => episode.watched)).toBe(true);

    episodeStatus = 500;
    fireEvent.click(screen.getByRole("checkbox", { name: "Extra" }));
    await waitFor(() => {
      expect(screen.getByRole("checkbox", { name: "Extra" })).not.toBeChecked();
    });
    expect(episodes[5]?.watched).toBe(false);
  });

  it("refetches episodes after a bulk mark and moves a finished show", async () => {
    const episodes = [
      episodeRow(50, 1, "Pilot", { watched: true, watchedOn: "2024-01-01" }),
      episodeRow(50, 2, "Finale"),
    ];
    const entry = tvEntry(50, "Shōgun", "watching", {
      version: 4,
      nextEpisode: {
        id: episodes[1]!.id,
        seasonNumber: 1,
        episodeNumber: 2,
        name: "Finale",
        airDate: "2024-01-08",
      },
      progress: {
        watched: 1,
        aired: 2,
        seasons: [{ seasonNumber: 1, watched: 1, aired: 2 }],
      },
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(50, 1, episodes)];
    const { navigate } = renderPage("tv-watching");
    const markSeason = await screen.findByRole("button", {
      name: "Mark season watched",
    });
    const before = calls.length;
    fireEvent.click(markSeason);
    answerWhen("Today");
    await waitFor(() => {
      const after = calls.slice(before);
      const post = after.findIndex(
        (call) =>
          call.method === "POST" &&
          call.url.endsWith(`/entries/${entry.id}/episodes`)
      );
      const refetch = after.findIndex(
        (call) =>
          call.method === "GET" &&
          call.url.endsWith(`/entries/${entry.id}/episodes`)
      );
      expect(post).toBeGreaterThanOrEqual(0);
      expect(refetch).toBeGreaterThan(post);
    });
    await waitFor(() => {
      expect(
        within(screen.getByRole("region", { name: "Watching" })).queryByText(
          "Shōgun"
        )
      ).toBeNull();
    });
    expect(
      within(
        screen.getByRole("complementary", { name: "Selected title details" })
      ).getAllByText("Shōgun").length
    ).toBeGreaterThan(0);
    expect(navigate).toHaveBeenCalledWith({
      to: "/dashboard/movies",
      search: { section: "tv-finished" },
    });
  });

  it("saves a season rating and a status without a favourite chip", async () => {
    const entry = tvEntry(60, "Severance", "watching", {
      version: 2,
      seasonRatings: [{ seasonNumber: 1, rating: 8, version: 3 }],
    });
    const episodes = [episodeRow(60, 1, "Pilot")];
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(60, 1, episodes, { rating: 8, ratingVersion: 3 }),
    ];
    renderPage("tv-watching");
    expect(await screen.findByRole("button", { name: "Paused" })).toBeTruthy();
    expect(screen.queryByRole("button", { name: "Favourite" })).toBeNull();
    await screen.findByRole("button", { name: "Mark season watched" });
    const groups = screen.getAllByRole("group", { name: "Rating" });
    fireEvent.click(
      within(groups[1]!).getByRole("button", { name: "Rate 3 stars" })
    );
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PUT" &&
            call.url.endsWith(`/entries/${entry.id}/seasons/1/rating`)
        )?.body
      ).toEqual({ rating: 6, expectedVersion: 3 });
    });
    fireEvent.click(screen.getByRole("button", { name: "Paused" }));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
        )?.body
      ).toEqual({ status: "paused", expectedVersion: 2 });
    });
  });

  it("adds a show from the dialog and opens one already on the shelf", async () => {
    const fresh = summary(70, "Fleabag", 2016, "Phoebe Waller-Bridge");
    fresh.summary.kind = "tv";
    const shelf = tvEntry(71, "Severance", "watching");
    entries.push(shelf);
    searchBody = { results: [fresh.summary, shelf.title] };
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.click(screen.getByRole("button", { name: "TV" }));
    fireEvent.change(screen.getByLabelText("Show (TMDB catalog)"), {
      target: { value: "Flea" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /Fleabag/ }));
    expect(screen.queryByLabelText("Date watched")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Start watching" }));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "POST" && call.url.endsWith("/api/watching/entries")
        )?.body
      ).toEqual({ titleId: fresh.summary.id, status: "watching" });
    });

    searchBody = {
      results: [{ ...fresh.summary, id: id(72, 1), title: "The Wire" }],
    };
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.click(screen.getByRole("button", { name: "TV" }));
    fireEvent.change(screen.getByLabelText("Show (TMDB catalog)"), {
      target: { value: "Wire" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /The Wire/ }));
    fireEvent.click(screen.getByRole("button", { name: "Add to watchlist" }));
    await waitFor(() => {
      expect(
        calls
          .filter(
            (call) =>
              call.method === "POST" &&
              call.url.endsWith("/api/watching/entries")
          )
          .at(-1)?.body
      ).toEqual({ titleId: id(72, 1), status: "watchlist" });
    });

    searchBody = { results: [shelf.title] };
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.click(screen.getByRole("button", { name: "TV" }));
    fireEvent.change(screen.getByLabelText("Show (TMDB catalog)"), {
      target: { value: "Severance" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /Severance/ }));
    expect(screen.getByText(/Already on your shelf: Watching/)).toBeTruthy();
    expect(
      screen.getByRole("button", { name: "Start watching" })
    ).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: "Open" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(
      within(
        screen.getByRole("complementary", { name: "Selected title details" })
      ).getAllByText("Severance").length
    ).toBeGreaterThan(0);
  });

  it("disables unaired episodes and keeps specials out of progress", async () => {
    const aired = episodeRow(80, 1, "Pilot", {
      watched: true,
      watchedOn: "2024-01-01",
    });
    const later = episodeRow(80, 2, "Unaired", { airDate: "2099-04-01" });
    const special = episodeRow(80, 1, "Inside the episode", {
      airDate: "2024-01-02",
    });
    special.id = id(800, 5);
    const entry = tvEntry(80, "Severance", "watching", {
      progress: {
        watched: 1,
        aired: 1,
        seasons: [{ seasonNumber: 1, watched: 1, aired: 1 }],
      },
      nextEpisode: null,
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(80, 1, [aired, later]),
      seasonRow(80, 0, [special]),
    ];
    renderPage("tv-watching");
    expect(
      await screen.findByRole("checkbox", { name: "Unaired" })
    ).toBeDisabled();
    fireEvent.click(screen.getByRole("button", { name: /Specials/ }));
    fireEvent.click(
      screen.getByRole("checkbox", { name: "Inside the episode" })
    );
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" &&
            call.url.endsWith(`/entries/${entry.id}/episodes`) &&
            call.body?.episodeId === special.id
        )
      ).toBe(true);
    });
    expect(screen.getAllByText("Season 1 · Ep 1 of 1").length).toBeGreaterThan(
      0
    );
  });

  it("does not call a show review saved when it was not, and sends it again", async () => {
    const entry = tvEntry(90, "Severance", "watching");
    const log = logOf(90, entry.id, entry.title, "2025-12-20", {
      review: "Dread.",
    });
    entries.push(entry);
    logs.push(log);
    renderPage("tv-watching");
    const review = await screen.findByDisplayValue("Dread.");
    const real = globalThis.fetch;
    let down = true;
    vi.stubGlobal("fetch", async (input: string, init?: RequestInit) =>
      down && init?.method === "PATCH"
        ? json({ error: "Kamille is offline" }, 503)
        : real(input, init)
    );
    fireEvent.change(review, { target: { value: "Still dread." } });
    expect(await screen.findByText("Kamille is offline")).toBeTruthy();
    expect(screen.getByText("Not saved")).toBeTruthy();
    expect(screen.queryByText("Saved")).toBeNull();
    // The same text, once the server is back.
    down = false;
    fireEvent.change(review, { target: { value: "Still dread" } });
    fireEvent.change(review, { target: { value: "Still dread." } });
    await waitFor(() =>
      expect(logs.some((log) => log.review === "Still dread.")).toBe(true)
    );
    expect(await screen.findByText("Saved")).toBeTruthy();
    expect(screen.queryByText("Kamille is offline")).toBeNull();
  });

  it("flushes a show review on unmount", async () => {
    const entry = tvEntry(90, "Severance", "watching");
    const log = logOf(90, entry.id, entry.title, "2025-12-20", {
      review: "Dread.",
    });
    entries.push(entry);
    logs.push(log);
    const view = renderPage("tv-watching");
    fireEvent.change(await screen.findByDisplayValue("Dread."), {
      target: { value: "Still dread." },
    });
    view.unmount();
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" &&
            call.url.endsWith(`/api/watching/logs/${log.id}`)
        )?.body
      ).toMatchObject({ review: "Still dread.", expectedVersion: 1 });
    });
  });

  it("keeps an episode ticked after the save and lets it be unticked", async () => {
    const episodes = [episodeRow(41, 1, "Cold Harbor")];
    const entry = tvEntry(41, "Severance", "watching", {
      version: 1,
      nextEpisode: {
        id: episodes[0]!.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Cold Harbor",
        airDate: "2024-01-01",
      },
      progress: {
        watched: 0,
        aired: 1,
        seasons: [{ seasonNumber: 1, watched: 0, aired: 1 }],
      },
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(41, 1, episodes)];
    renderPage("tv-watching");
    fireEvent.click(
      await screen.findByRole("checkbox", { name: "Cold Harbor" })
    );
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" &&
            call.body?.episodeId === episodes[0]!.id &&
            call.body.watched === true
        )
      ).toBe(true);
    });
    expect(screen.getByRole("checkbox", { name: "Cold Harbor" })).toBeChecked();
    fireEvent.click(screen.getByRole("checkbox", { name: "Cold Harbor" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" &&
            call.body?.episodeId === episodes[0]!.id &&
            call.body.watched === false
        )
      ).toBe(true);
    });
  });

  it("rates a season again after an episode tick uses the new version", async () => {
    const episodes = [episodeRow(42, 1, "Pilot")];
    const entry = tvEntry(42, "Severance", "watching", {
      version: 1,
      seasonRatings: [{ seasonNumber: 1, rating: 8, version: 1 }],
      nextEpisode: {
        id: episodes[0]!.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Pilot",
        airDate: "2024-01-01",
      },
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(42, 1, episodes, { rating: 8, ratingVersion: 1 }),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    const groups = screen.getAllByRole("group", { name: "Rating" });
    fireEvent.click(
      within(groups[1]!).getByRole("button", { name: "Rate 3 stars" })
    );
    await waitFor(() => {
      expect(
        calls.some(
          (call) => call.method === "PUT" && call.body?.expectedVersion === 1
        )
      ).toBe(true);
    });
    fireEvent.click(screen.getByRole("checkbox", { name: "Pilot" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" && call.body?.episodeId === episodes[0]!.id
        )
      ).toBe(true);
    });
    fireEvent.click(
      within(screen.getAllByRole("group", { name: "Rating" })[1]!).getByRole(
        "button",
        { name: "Rate 5 stars" }
      )
    );
    await waitFor(() => {
      const ratings = calls.filter(
        (call) => call.method === "PUT" && call.url.includes("/rating")
      );
      expect(ratings.at(-1)?.body).toEqual({ rating: 10, expectedVersion: 2 });
    });
  });

  it("clears a season rating and rates it again", async () => {
    const episodes = [episodeRow(43, 1, "Pilot")];
    const entry = tvEntry(43, "Severance", "watching", {
      seasonRatings: [{ seasonNumber: 1, rating: 8, version: 4 }],
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(43, 1, episodes, { rating: 8, ratingVersion: 4 }),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    const groups = screen.getAllByRole("group", { name: "Rating" });
    fireEvent.click(
      within(groups[1]!).getByRole("button", { name: "Rate 4 stars" })
    );
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PUT" &&
            call.body?.rating === null &&
            call.body.expectedVersion === 4
        )
      ).toBe(true);
    });
    fireEvent.click(
      within(screen.getAllByRole("group", { name: "Rating" })[1]!).getByRole(
        "button",
        { name: "Rate 3 stars" }
      )
    );
    await waitFor(() => {
      const ratings = calls.filter((call) => call.method === "PUT");
      expect(ratings.at(-1)?.body).toEqual({ rating: 6 });
      expect(ratings.at(-1)?.body).not.toHaveProperty("expectedVersion");
    });
  });

  it("sends a show review with keepalive when the page hides", async () => {
    const entry = tvEntry(44, "Severance", "watching");
    const log = logOf(44, entry.id, entry.title, "2025-12-20", {
      review: "Dread.",
    });
    entries.push(entry);
    logs.push(log);
    renderPage("tv-watching");
    fireEvent.change(await screen.findByDisplayValue("Dread."), {
      target: { value: "Kept." },
    });
    fireEvent(window, new Event("pagehide"));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" &&
            call.url.endsWith(`/api/watching/logs/${log.id}`)
        )
      ).toMatchObject({
        keepalive: true,
        body: { review: "Kept.", expectedVersion: 1 },
      });
    });
  });

  it("asks when a season or a run of episodes was watched", async () => {
    const episodes = [1, 2, 3].map((number) =>
      episodeRow(46, number, `Beat ${number}`)
    );
    const entry = tvEntry(46, "Criminal Minds", "watching", { version: 3 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(46, 1, episodes)];
    renderPage("tv-watching");
    const posts = () =>
      calls
        .filter(
          (call) => call.method === "POST" && call.url.endsWith("/episodes")
        )
        .map((call) => call.body);

    const upTo = await screen.findByRole("button", {
      name: "Mark up to episode 2",
    });
    fireEvent.click(upTo);
    fireEvent.keyDown(
      screen.getByRole("dialog", { name: "When did you watch these?" }),
      { key: "Escape" }
    );
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).toBeNull();
    });
    expect(posts()).toEqual([]);

    fireEvent.click(upTo);
    answerWhen("Earlier, no date");
    await waitFor(() => {
      expect(posts()).toHaveLength(1);
    });
    expect(posts()[0]).toMatchObject({
      watched: true,
      upTo: { seasonNumber: 1, episodeNumber: 2 },
      watchedOn: null,
    });

    fireEvent.click(
      screen.getByRole("button", { name: "Mark season watched" })
    );
    answerWhen("Today");
    await waitFor(() => {
      expect(posts()).toHaveLength(2);
    });
    expect(posts()[1]).toMatchObject({
      watched: true,
      seasonNumber: 1,
      watchedOn: localCalendarDay(),
    });
  });

  it("keeps a tick made while a bulk mark is reloading", async () => {
    const episodes = [1, 2, 3, 4, 5, 6, 7].map((number) =>
      episodeRow(45, number, `Beat ${number}`)
    );
    const entry = tvEntry(45, "Severance", "watching", { version: 3 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(45, 1, episodes)];
    renderPage("tv-watching");
    await screen.findByRole("checkbox", { name: "Beat 7" });
    holdEpisodeReads = 1;
    fireEvent.click(
      screen.getByRole("button", { name: "Mark up to episode 5" })
    );
    answerWhen("Today");
    await waitFor(() => {
      expect(
        calls.some((call) => call.method === "POST" && call.body?.upTo != null)
      ).toBe(true);
    });
    fireEvent.click(screen.getByRole("checkbox", { name: "Beat 7" }));
    releaseEpisodeRead?.();
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" &&
            call.body?.episodeId === episodes[6]!.id &&
            call.body.watched === true
        )
      ).toBe(true);
    });
    expect(screen.getByRole("checkbox", { name: "Beat 7" })).toBeChecked();
  });

  it("ignores an older film entry that arrives after a newer save", async () => {
    renderPage();
    await openParasite();
    fireEvent.click(screen.getByRole("button", { name: "Rate 4 stars" }));
    await waitFor(() => {
      expect(
        calls.some(
          (call) => call.method === "PATCH" && call.body?.expectedVersion === 4
        )
      ).toBe(true);
    });
    const current = entries.find((entry) => entry.id === PARASITE);
    staleEntryOnce = current
      ? { ...structuredClone(current), version: 1 }
      : null;
    conflict = true;
    fireEvent.click(screen.getByRole("button", { name: "Liked" }));
    expect(
      await screen.findByText(
        "This changed since you loaded it. Refresh and try again."
      )
    ).toBeTruthy();
    conflict = false;
    fireEvent.click(screen.getByRole("button", { name: "Liked" }));
    await waitFor(() => {
      const patches = calls.filter(
        (call) =>
          call.method === "PATCH" && call.url.endsWith(`/entries/${PARASITE}`)
      );
      expect(patches.at(-1)?.body?.expectedVersion).toBe(5);
    });
  });

  it("shows the server message when an episode mark conflicts", async () => {
    const episodes = [episodeRow(46, 1, "Pilot"), episodeRow(46, 2, "Next")];
    const entry = tvEntry(46, "Severance", "watching", {
      version: 2,
      nextEpisode: {
        id: episodes[0]!.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Pilot",
        airDate: "2024-01-01",
      },
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(46, 1, episodes)];
    renderPage("tv-watching");
    fireEvent.click(await screen.findByRole("checkbox", { name: "Pilot" }));
    await waitFor(() => {
      expect(screen.getByRole("checkbox", { name: "Pilot" })).toBeChecked();
    });
    staleEntryOnce = { ...structuredClone(entry), version: 1 };
    episodeStatus = 409;
    episodeError = "This changed since you loaded it. Refresh and try again.";
    fireEvent.click(screen.getByRole("checkbox", { name: "Next" }));
    expect(await screen.findByText(CONFLICT_NOTICE)).toBeTruthy();
    episodeStatus = 200;
    fireEvent.click(screen.getByRole("checkbox", { name: "Next" }));
    await waitFor(() => {
      const marks = calls.filter(
        (call) =>
          call.method === "POST" && call.body?.episodeId === episodes[1]!.id
      );
      expect(marks.at(-1)?.body?.expectedVersion).toBe(3);
    });
  });

  it("opens a watching row from the keyboard", async () => {
    entries.push(
      tvEntry(47, "Severance", "watching"),
      tvEntry(48, "The Bear", "watching")
    );
    renderPage("tv-watching");
    const row = await screen.findByRole("button", { name: /The Bear/ });
    row.focus();
    fireEvent.keyDown(row, { key: "Enter" });
    expect(
      within(
        screen.getByRole("complementary", { name: "Selected title details" })
      ).getAllByText("The Bear").length
    ).toBeGreaterThan(0);
  });

  it("logs a show watch and then saves a review", async () => {
    const episodes = [episodeRow(49, 1, "Pilot")];
    const entry = tvEntry(49, "Severance", "watching", { version: 2 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(49, 1, episodes)];
    renderPage("tv-watching");
    const panel = await screen.findByRole("complementary", {
      name: "Selected title details",
    });
    await within(panel).findByRole("button", { name: "Mark season watched" });
    fireEvent.click(within(panel).getByRole("button", { name: "Log a watch" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).queryByLabelText("Film (TMDB catalog)")).toBeNull();
    fireEvent.change(within(dialog).getByLabelText("Review & notes"), {
      target: { value: "A duel." },
    });
    fireEvent.change(within(dialog).getByLabelText("What you watched"), {
      target: { value: "1" },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Save watch" }));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "POST" && call.url.endsWith("/api/watching/logs")
        )?.body
      ).toMatchObject({
        titleId: entry.title.id,
        review: "A duel.",
        target: "season",
        seasonNumber: 1,
      });
      expect(
        calls.find(
          (call) =>
            call.method === "POST" && call.url.endsWith("/api/watching/logs")
        )?.body
      ).not.toHaveProperty("expectedVersion");
    });
    await waitFor(() => {
      expect(within(panel).getByText(/First watch · Season 1/)).toBeTruthy();
    });
    expect(within(panel).queryByText("No watches yet.")).toBeNull();
    fireEvent.change(await screen.findByDisplayValue("A duel."), {
      target: { value: "Still a duel." },
    });
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" &&
            typeof call.url === "string" &&
            call.url.includes("/api/watching/logs/") &&
            call.body?.review === "Still a duel." &&
            call.body.expectedVersion === 1
        )
      ).toBe(true);
    });
  });

  it("keeps a tick that lands before the watchlist refetch", async () => {
    const episodes = [episodeRow(100, 1, "Alpha"), episodeRow(100, 2, "Beta")];
    const entry = tvEntry(100, "Watchlist Show", "watchlist", {
      version: 1,
      nextEpisode: {
        id: episodes[0]!.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Alpha",
        airDate: "2024-01-01",
      },
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(100, 1, episodes)];
    renderPage("tv-watchlist");
    const alpha = await screen.findByRole("checkbox", { name: "Alpha" });
    const beta = screen.getByRole("checkbox", { name: "Beta" });
    holdEpisodeReads = 1;
    fireEvent.click(alpha);
    fireEvent.click(beta);
    await waitFor(() => {
      const marks = calls.filter(
        (call) =>
          call.method === "POST" &&
          call.url.endsWith(`/entries/${entry.id}/episodes`)
      );
      expect(marks.map((call) => call.body?.episodeId)).toEqual([
        episodes[0]!.id,
        episodes[1]!.id,
      ]);
    });
    expect(beta).toBeChecked();
    expect(alpha).toBeChecked();
    releaseEpisodeRead?.();
    await waitFor(() => {
      expect(beta).toBeChecked();
    });
    expect(alpha).toBeChecked();
    expect(episodes[1]?.watched).toBe(true);
  });

  it("keeps a tick when a window-focus refetch read the list earlier", async () => {
    const episodes = [episodeRow(101, 1, "Alpha"), episodeRow(101, 2, "Beta")];
    const entry = tvEntry(101, "Focus Show", "watching", { version: 1 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(101, 1, episodes)];
    renderPage("tv-watching");
    const beta = await screen.findByRole("checkbox", { name: "Beta" });
    holdEpisodeReads = 1;
    refetchOnFocus();
    await waitFor(() => expect(releaseEpisodeRead).toBeTruthy());
    fireEvent.click(beta);
    await waitFor(() => {
      expect(beta).toBeChecked();
    });
    releaseEpisodeRead?.();
    await waitFor(() => {
      expect(beta).toBeChecked();
    });
    expect(episodes[1]?.watched).toBe(true);
  });

  it("marks the row episode before the first list arrives without an empty flash", async () => {
    const episodes = [1, 2, 3].map((number) =>
      episodeRow(102, number, `Part ${number}`)
    );
    const entry = tvEntry(102, "Early Mark", "watching", {
      version: 1,
      nextEpisode: {
        id: episodes[2]!.id,
        seasonNumber: 1,
        episodeNumber: 3,
        name: "Part 3",
        airDate: "2024-01-01",
      },
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(102, 1, episodes)];
    holdEpisodeReads = 1;
    renderPage("tv-watching");
    const list = await screen.findByRole("region", { name: "Watching" });
    const mark = await within(list).findByRole("button", {
      name: "Mark S1E3 watched",
    });
    expect(screen.queryByText("No episodes yet.")).toBeNull();
    fireEvent.click(mark);
    expect(screen.queryByText("No episodes yet.")).toBeNull();
    await waitFor(() => {
      expect(screen.getByRole("checkbox", { name: "Part 3" })).toBeChecked();
    });
    expect(screen.queryByText("No episodes yet.")).toBeNull();
    expect(episodes[2]?.watched).toBe(true);
  });

  it("sends the viewer's own day with each watched mark, not the UTC day", async () => {
    // 10:34 PM on Monday Dec 14 in New York is already Dec 15 in UTC.
    clock.zone = "America/New_York";
    vi.useFakeTimers({ toFake: ["Date"] });
    vi.setSystemTime(new Date("2026-12-15T03:34:00.000Z"));
    try {
      const episodes = [1, 2, 3].map((number) =>
        episodeRow(104, number, `Part ${number}`)
      );
      const entry = tvEntry(104, "Late Night", "watching", {
        version: 1,
        nextEpisode: {
          id: episodes[0]!.id,
          seasonNumber: 1,
          episodeNumber: 1,
          name: "Part 1",
          airDate: "2024-01-01",
        },
      });
      entries.push(entry);
      seasonsByEntry[entry.id] = [seasonRow(104, 1, episodes)];
      renderPage("tv-watching");
      const list = await screen.findByRole("region", { name: "Watching" });
      fireEvent.click(
        await within(list).findByRole("button", { name: "Mark S1E1 watched" })
      );
      await waitFor(() => {
        expect(screen.getByRole("checkbox", { name: "Part 1" })).toBeChecked();
      });
      fireEvent.click(screen.getByRole("checkbox", { name: "Part 2" }));
      await waitFor(() => {
        expect(screen.getByRole("checkbox", { name: "Part 2" })).toBeChecked();
      });
      fireEvent.click(screen.getByRole("checkbox", { name: "Part 2" }));
      await waitFor(() => {
        expect(
          screen.getByRole("checkbox", { name: "Part 2" })
        ).not.toBeChecked();
      });
      fireEvent.click(
        screen.getByRole("button", { name: "Mark season watched" })
      );
      answerWhen("Today");
      const marks = () =>
        calls.filter(
          (call) =>
            call.method === "POST" &&
            call.url.endsWith(`/entries/${entry.id}/episodes`)
        );
      await waitFor(() => {
        expect(marks()).toHaveLength(4);
      });
      expect(
        marks().map((call) => [call.body?.watched, call.body?.watchedOn])
      ).toEqual([
        [true, "2026-12-14"],
        [true, "2026-12-14"],
        [false, undefined],
        [true, "2026-12-14"],
      ]);
      await waitFor(() => {
        expect(episodes.every((episode) => episode.watched)).toBe(true);
      });
      expect(episodes.map((episode) => episode.watchedOn)).toEqual([
        "2026-12-14",
        "2026-12-14",
        "2026-12-14",
      ]);
    } finally {
      vi.useRealTimers();
      clock.zone = undefined;
    }
  });

  it("keeps a season rating clicked while the season mark is in flight", async () => {
    const episodes = [episodeRow(103, 1, "Pilot")];
    const entry = tvEntry(103, "Rated Later", "watching", { version: 1 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(103, 1, episodes)];
    renderPage("tv-watching");
    const mark = await screen.findByRole("button", {
      name: "Mark season watched",
    });
    holdEpisodePosts = 1;
    fireEvent.click(mark);
    answerWhen("Today");
    const season = screen.getAllByRole("group", { name: "Rating" })[1]!;
    fireEvent.click(
      within(season).getByRole("button", { name: "Rate 4 stars" })
    );
    expect(filledStars(season)).toBe(4);
    await releaseNextEpisodePost();
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PUT" &&
            call.url.endsWith(`/entries/${entry.id}/seasons/1/rating`) &&
            call.body?.rating === 8
        )
      ).toBe(true);
      expect(screen.getByRole("checkbox", { name: "Pilot" })).toBeChecked();
      expect(
        filledStars(screen.getAllByRole("group", { name: "Rating" })[1]!)
      ).toBe(4);
    });
    expect(episodes[0]?.watched).toBe(true);
    expect(seasonsByEntry[entry.id]?.[0]?.rating).toBe(8);
  });

  it("ends unticked when a tick and an untick race a reload", async () => {
    const episodes = [episodeRow(104, 1, "Pilot")];
    const entry = tvEntry(104, "Untick Wins", "watching", { version: 1 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(104, 1, episodes)];
    renderPage("tv-watching");
    const box = await screen.findByRole("checkbox", { name: "Pilot" });
    holdEpisodePosts = 2;
    fireEvent.click(box);
    fireEvent.click(box);
    expect(box).not.toBeChecked();
    await releaseNextEpisodePost();
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" &&
            call.body?.episodeId === episodes[0]!.id &&
            call.body.watched === true
        )
      ).toBe(true);
    });
    holdEpisodeReads = 1;
    refetchOnFocus();
    await waitFor(() => expect(releaseEpisodeRead).toBeTruthy());
    await releaseNextEpisodePost();
    await waitFor(() => {
      const marks = calls.filter(
        (call) =>
          call.method === "POST" && call.body?.episodeId === episodes[0]!.id
      );
      expect(marks.map((call) => call.body?.watched)).toEqual([true, false]);
    });
    expect(box).not.toBeChecked();
    releaseEpisodeRead?.();
    await waitFor(() => {
      expect(box).not.toBeChecked();
    });
    expect(episodes[0]?.watched).toBe(false);
  });

  it("follows tick, untick, and tick on screen before the requests finish", async () => {
    const episodes = [episodeRow(105, 1, "Pilot")];
    const entry = tvEntry(105, "Three Clicks", "watching", { version: 1 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(105, 1, episodes)];
    renderPage("tv-watching");
    const box = await screen.findByRole("checkbox", { name: "Pilot" });
    holdEpisodePosts = 3;
    fireEvent.click(box);
    expect(box).toBeChecked();
    fireEvent.click(box);
    expect(box).not.toBeChecked();
    fireEvent.click(box);
    expect(box).toBeChecked();
    await releaseNextEpisodePost();
    await releaseNextEpisodePost();
    await releaseNextEpisodePost();
    await waitFor(() => {
      const marks = calls.filter(
        (call) =>
          call.method === "POST" && call.body?.episodeId === episodes[0]!.id
      );
      expect(marks.map((call) => call.body?.expectedVersion)).toEqual([
        1, 2, 3,
      ]);
      expect(marks.map((call) => call.body?.watched)).toEqual([
        true,
        false,
        true,
      ]);
    });
    expect(box).toBeChecked();
    expect(episodes[0]?.watched).toBe(true);
  });

  it("keeps the second season rating when the first request fails", async () => {
    const episodes = [episodeRow(106, 1, "Pilot")];
    const entry = tvEntry(106, "Two Stars", "watching", { version: 1 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(106, 1, episodes)];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    const season = screen.getAllByRole("group", { name: "Rating" })[1]!;
    failRatings = 1;
    fireEvent.click(
      within(season).getByRole("button", { name: "Rate 4 stars" })
    );
    fireEvent.click(
      within(season).getByRole("button", { name: "Rate 2 stars" })
    );
    await waitFor(() => {
      const ratings = calls.filter(
        (call) =>
          call.method === "PUT" &&
          call.url.endsWith(`/entries/${entry.id}/seasons/1/rating`)
      );
      expect(ratings.map((call) => call.body?.rating)).toEqual([8, 4]);
    });
    expect(filledStars(season)).toBe(2);
    expect(seasonsByEntry[entry.id]?.[0]?.rating).toBe(4);
  });

  it("rates a season again after leaving and after a conflicting save", async () => {
    const episodes = [episodeRow(107, 1, "Pilot")];
    const other = tvEntry(108, "Other Show", "watching");
    const entry = tvEntry(107, "Rated Show", "watching", {
      version: 2,
      seasonRatings: [{ seasonNumber: 1, rating: 8, version: 4 }],
    });
    entries.push(entry, other);
    seasonsByEntry[entry.id] = [
      seasonRow(107, 1, episodes, { rating: 8, ratingVersion: 4 }),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    const seasonStars = () =>
      screen.getAllByRole("group", { name: "Rating" })[1]!;
    fireEvent.click(
      within(seasonStars()).getByRole("button", { name: "Rate 3 stars" })
    );
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PUT" &&
            call.body?.rating === 6 &&
            call.body.expectedVersion === 4
        )
      ).toBe(true);
    });
    const list = screen.getByRole("region", { name: "Watching" });
    fireEvent.click(within(list).getByRole("button", { name: /Other Show/ }));
    fireEvent.click(within(list).getByRole("button", { name: /Rated Show/ }));
    await screen.findByRole("button", { name: "Mark season watched" });
    fireEvent.click(
      within(seasonStars()).getByRole("button", { name: "Rate 5 stars" })
    );
    await waitFor(() => {
      const ratings = calls.filter(
        (call) =>
          call.method === "PUT" &&
          call.url.endsWith(`/entries/${entry.id}/seasons/1/rating`)
      );
      expect(ratings.at(-1)?.body).toEqual({ rating: 10, expectedVersion: 5 });
    });

    const stored = seasonsByEntry[entry.id]?.[0];
    if (stored) {
      stored.ratingVersion = 9;
    }
    const rating = entry.seasonRatings?.find((item) => item.seasonNumber === 1);
    if (rating) {
      rating.version = 9;
    }
    fireEvent.click(
      within(seasonStars()).getByRole("button", { name: "Rate 4 stars" })
    );
    expect(await screen.findByText(CONFLICT_NOTICE)).toBeTruthy();
    await screen.findByRole("button", { name: "Mark season watched" });
    fireEvent.click(
      within(screen.getAllByRole("group", { name: "Rating" })[1]!).getByRole(
        "button",
        { name: "Rate 2 stars" }
      )
    );
    await waitFor(() => {
      const ratings = calls.filter(
        (call) =>
          call.method === "PUT" &&
          call.url.endsWith(`/entries/${entry.id}/seasons/1/rating`)
      );
      expect(ratings.at(-1)?.body).toEqual({ rating: 4, expectedVersion: 9 });
    });
  });

  it("logs a show after the entry version moved without sending that version", async () => {
    const episodes = [episodeRow(109, 1, "Pilot")];
    const entry = tvEntry(109, "Logged Show", "watching", { version: 2 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(109, 1, episodes)];
    renderPage("tv-watching");
    fireEvent.click(await screen.findByRole("checkbox", { name: "Pilot" }));
    await waitFor(() => {
      expect(entry.version).toBe(3);
    });
    const panel = screen.getByRole("complementary", {
      name: "Selected title details",
    });
    fireEvent.click(within(panel).getByRole("button", { name: "Log a watch" }));
    fireEvent.click(screen.getByRole("button", { name: "Save watch" }));
    await waitFor(() => {
      const logged = calls.find(
        (call) =>
          call.method === "POST" && call.url.endsWith("/api/watching/logs")
      );
      expect(logged?.body?.titleId).toBe(entry.title.id);
      expect(logged?.body).not.toHaveProperty("expectedVersion");
    });
    expect(entry.version).toBe(3);
    expect(
      screen.queryByText(
        "This changed since you loaded it. Refresh and try again."
      )
    ).toBeNull();
  });

  it("keeps a newer review when a stale diary refetch lands", async () => {
    const entry = tvEntry(110, "Reviewed Show", "watching");
    const log = logOf(110, entry.id, entry.title, "2025-12-20", {
      review: "Dread.",
    });
    entries.push(entry);
    logs.push(log);
    const view = renderPage("tv-watching");
    const showReview = await screen.findByDisplayValue("Dread.");
    fireEvent.change(showReview, { target: { value: "Kept on the show." } });
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" &&
            call.url.endsWith(`/api/watching/logs/${log.id}`) &&
            call.body?.review === "Kept on the show."
        )
      ).toBe(true);
    });
    staleDiaryOnce = true;
    refetchOnFocus();
    await waitFor(() => {
      expect(
        calls.filter((call) => call.url.endsWith("/api/watching/diary")).length
      ).toBeGreaterThan(1);
    });
    expect(screen.getByDisplayValue("Kept on the show.")).toBeTruthy();
    view.unmount();

    renderPage();
    await openParasite();
    const filmReview = screen.getByDisplayValue("Still hits.");
    fireEvent.change(filmReview, { target: { value: "Kept on the film." } });
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" &&
            call.url.endsWith(`/api/watching/logs/${PARASITE_LOG}`) &&
            call.body?.review === "Kept on the film."
        )
      ).toBe(true);
    });
    staleDiaryOnce = true;
    refetchOnFocus();
    await waitFor(() => {
      expect(
        calls.filter((call) => call.url.endsWith("/api/watching/diary")).length
      ).toBeGreaterThan(2);
    });
    expect(screen.getByDisplayValue("Kept on the film.")).toBeTruthy();
  });

  it("marks from the keyboard on Mark and does not select the row", async () => {
    const episodes = [episodeRow(111, 1, "Pilot")];
    const entry = tvEntry(111, "Keyed Show", "watching", {
      version: 1,
      nextEpisode: {
        id: episodes[0]!.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Pilot",
        airDate: "2024-01-01",
      },
    });
    const other = tvEntry(112, "Quiet Show", "watching");
    entries.push(entry, other);
    seasonsByEntry[entry.id] = [seasonRow(111, 1, episodes)];
    renderPage("tv-watching");
    const list = await screen.findByRole("region", { name: "Watching" });
    const mark = await within(list).findByRole("button", {
      name: "Mark S1E1 watched",
    });
    expect(mark.closest("button")).toBe(mark);
    const panel = screen.getByRole("complementary", {
      name: "Selected title details",
    });
    expect(within(panel).getAllByText("Keyed Show").length).toBeGreaterThan(0);
    mark.focus();
    fireEvent.keyDown(mark, { key: "Enter" });
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "POST" &&
            call.body?.episodeId === episodes[0]!.id &&
            call.body.watched === true
        )
      ).toBe(true);
    });
    expect(within(panel).queryByText("Quiet Show")).toBeNull();
    expect(within(panel).getAllByText("Keyed Show").length).toBeGreaterThan(0);
    expect(screen.getByRole("checkbox", { name: "Pilot" })).toBeChecked();
  });

  it("follows a newer status when nothing is waiting to save", async () => {
    const entry = tvEntry(113, "Status Show", "watching", { version: 2 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(113, 1, [episodeRow(113, 1, "Pilot")]),
    ];
    renderPage("tv-watching");
    const panel = await screen.findByRole("complementary", {
      name: "Selected title details",
    });
    expect(
      await within(panel).findByRole("button", { name: "Watching" })
    ).toHaveAttribute("aria-pressed", "true");
    entry.status = "paused";
    entry.version = 4;
    refetchOnFocus();
    await waitFor(() => {
      expect(
        within(panel).getByRole("button", { name: "Paused" })
      ).toHaveAttribute("aria-pressed", "true");
    });
    fireEvent.click(within(panel).getByRole("button", { name: "Watching" }));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
        )?.body
      ).toEqual({ status: "watching", expectedVersion: 4 });
    });
  });

  it("asks before discarding a show log and focuses the date", async () => {
    const entry = tvEntry(114, "Dialog Show", "watching");
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(114, 1, [episodeRow(114, 1, "Pilot")]),
    ];
    renderPage("tv-watching");
    const panel = await screen.findByRole("complementary", {
      name: "Selected title details",
    });
    await within(panel).findByRole("button", { name: "Mark season watched" });
    fireEvent.click(within(panel).getByRole("button", { name: "Log a watch" }));
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => {
      expect(document.activeElement).toBe(
        within(dialog).getByLabelText("Date watched")
      );
    });
    fireEvent.change(within(dialog).getByLabelText("Review & notes"), {
      target: { value: "Not yet." },
    });
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(await screen.findByText("Discard this watch?")).toBeTruthy();
  });

  it("shows the next episode when nothing has aired", async () => {
    const entry = tvEntry(115, "Un aired", "watching", {
      progress: {
        watched: 0,
        aired: 0,
        seasons: [{ seasonNumber: 1, watched: 0, aired: 0 }],
      },
      nextEpisode: null,
      upcomingEpisode: {
        seasonNumber: 1,
        episodeNumber: 1,
        airDate: "2099-04-02",
      },
    });
    entries.push(entry);
    renderPage("tv-watching");
    const panel = await screen.findByRole("complementary", {
      name: "Selected title details",
    });
    expect(await within(panel).findByText("Next S1E1 · Apr 2")).toBeTruthy();
    expect(within(panel).getByText("Progress")).toBeTruthy();
  });

  it("uses the server aired flag instead of the air date", async () => {
    const counted = episodeRow(116, 1, "Undated", {
      airDate: null,
      aired: true,
    });
    const skipped = episodeRow(116, 2, "Dated but unaired", {
      airDate: "2020-01-01",
      aired: false,
    });
    const entry = tvEntry(116, "Aired Flag", "watching", {
      progress: {
        watched: 0,
        aired: 1,
        seasons: [{ seasonNumber: 1, watched: 0, aired: 1 }],
      },
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(116, 1, [counted, skipped])];
    renderPage("tv-watching");
    expect(
      await screen.findByRole("checkbox", { name: "Undated" })
    ).toBeEnabled();
    expect(
      screen.getByRole("checkbox", { name: "Dated but unaired" })
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: "Mark up to episode 1" })
    ).toBeEnabled();
    expect(
      screen.getByRole("button", { name: "Mark up to episode 2" })
    ).toBeDisabled();
    expect(
      screen.getByRole("button", { name: /Season 1 · 0 of 1/ })
    ).toBeTruthy();
  });

  it("puts a season rating back when the request fails", async () => {
    const episodes = [episodeRow(117, 1, "Pilot")];
    const entry = tvEntry(117, "Rollback", "watching", {
      seasonRatings: [{ seasonNumber: 1, rating: 8, version: 2 }],
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(117, 1, episodes, { rating: 8, ratingVersion: 2 }),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    const season = screen.getAllByRole("group", { name: "Rating" })[1]!;
    expect(filledStars(season)).toBe(4);
    failRatings = 1;
    fireEvent.click(
      within(season).getByRole("button", { name: "Rate 2 stars" })
    );
    expect(filledStars(season)).toBe(2);
    await waitFor(() => {
      expect(filledStars(season)).toBe(4);
    });
    expect(seasonsByEntry[entry.id]?.[0]?.rating).toBe(8);
  });

  it("does not change section when a save finishes after the show was left", async () => {
    const staying = tvEntry(118, "Staying Show", "watching");
    const leaving = tvEntry(119, "Leaving Show", "watching", { version: 3 });
    entries.push(leaving, staying);
    seasonsByEntry[leaving.id] = [
      seasonRow(119, 1, [episodeRow(119, 1, "Pilot")]),
    ];
    seasonsByEntry[staying.id] = [
      seasonRow(118, 1, [episodeRow(118, 1, "Cold Open")]),
    ];
    const { navigate } = renderPage("tv-watching");
    const panel = await screen.findByRole("complementary", {
      name: "Selected title details",
    });
    expect(
      (await within(panel).findAllByText("Leaving Show")).length
    ).toBeGreaterThan(0);
    holdPatches = 1;
    fireEvent.click(within(panel).getByRole("button", { name: "Finished" }));
    await waitFor(() => expect(releasePatch).toBeTruthy());
    const list = screen.getByRole("region", { name: "Watching" });
    fireEvent.click(within(list).getByRole("button", { name: /Staying Show/ }));
    expect(within(panel).getAllByText("Staying Show").length).toBeGreaterThan(
      0
    );
    releasePatch?.();
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" &&
            call.url.endsWith(`/entries/${leaving.id}`) &&
            call.body?.status === "finished"
        )
      ).toBe(true);
    });
    expect(navigate).not.toHaveBeenCalledWith({
      to: "/dashboard/movies",
      search: { section: "tv-finished" },
    });
    expect(within(panel).getAllByText("Staying Show").length).toBeGreaterThan(
      0
    );
  });

  async function releaseNextEpisodePost() {
    await waitFor(() => expect(episodePostReleases.length).toBeGreaterThan(0));
    episodePostReleases.shift()?.();
  }

  async function releaseNextRatingPut() {
    await waitFor(() => expect(ratingPutReleases.length).toBeGreaterThan(0));
    ratingPutReleases.shift()?.();
  }

  it("drops the episode marks queued behind a conflict", async () => {
    const episodes = [1, 2, 3].map((number) =>
      episodeRow(120, number, `Part ${number}`)
    );
    const entry = tvEntry(120, "Queued Show", "watching", { version: 4 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(120, 1, episodes)];
    renderPage("tv-watching");
    const boxes = await Promise.all(
      episodes.map((episode) =>
        screen.findByRole("checkbox", { name: episode.name! })
      )
    );
    holdEpisodePosts = 1;
    episodeStatus = 409;
    for (const box of boxes) {
      fireEvent.click(box);
    }
    await releaseNextEpisodePost();
    await waitFor(() => {
      const marks = calls.filter(
        (call) =>
          call.method === "POST" &&
          call.url.endsWith(`/entries/${entry.id}/episodes`)
      );
      expect(marks).toHaveLength(1);
      expect(marks[0]?.body?.episodeId).toBe(episodes[0]!.id);
      for (const episode of episodes) {
        expect(
          screen.getByRole("checkbox", { name: episode.name! })
        ).not.toBeChecked();
      }
    });
    expect(screen.getAllByText(CONFLICT_NOTICE)).toHaveLength(1);
    expect(episodes.every((episode) => episode.watched === false)).toBe(true);
  });

  it("keeps two season ratings in order when the show is left and reopened", async () => {
    const episodes = [episodeRow(121, 1, "Pilot")];
    const other = tvEntry(122, "Other Show", "watching");
    const entry = tvEntry(121, "Rated Show", "watching", {
      version: 2,
      seasonRatings: [{ seasonNumber: 1, rating: 8, version: 4 }],
    });
    entries.push(entry, other);
    seasonsByEntry[entry.id] = [
      seasonRow(121, 1, episodes, { rating: 8, ratingVersion: 4 }),
    ];
    seasonsByEntry[other.id] = [
      seasonRow(122, 1, [episodeRow(122, 1, "Cold Open")]),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    const seasonStars = () =>
      screen.getAllByRole("group", { name: "Rating" })[1]!;
    holdRatingPuts = 1;
    fireEvent.click(
      within(seasonStars()).getByRole("button", { name: "Rate 3 stars" })
    );
    const list = screen.getByRole("region", { name: "Watching" });
    fireEvent.click(within(list).getByRole("button", { name: /Other Show/ }));
    fireEvent.click(within(list).getByRole("button", { name: /Rated Show/ }));
    await screen.findByRole("button", { name: "Mark season watched" });
    fireEvent.click(
      within(seasonStars()).getByRole("button", { name: "Rate 5 stars" })
    );
    expect(filledStars(seasonStars())).toBe(5);
    await releaseNextRatingPut();
    await waitFor(() => {
      const ratings = calls.filter(
        (call) =>
          call.method === "PUT" &&
          call.url.endsWith(`/entries/${entry.id}/seasons/1/rating`)
      );
      expect(ratings.map((call) => call.body)).toEqual([
        { rating: 6, expectedVersion: 4 },
        { rating: 10, expectedVersion: 5 },
      ]);
      expect(filledStars(seasonStars())).toBe(5);
    });
  });

  it("keeps a row mark disabled until it returns, then marks the next one", async () => {
    const first = episodeRow(123, 1, "Alpha");
    const second = episodeRow(123, 2, "Beta");
    const third = episodeRow(123, 3, "Gamma");
    const showA = tvEntry(123, "Show A", "watching", {
      version: 1,
      progress: {
        watched: 0,
        aired: 3,
        seasons: [{ seasonNumber: 1, watched: 0, aired: 3 }],
      },
      nextEpisode: {
        id: first.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Alpha",
        airDate: "2024-01-01",
      },
    });
    const showB = tvEntry(124, "Show B", "watching");
    entries.push(showA, showB);
    seasonsByEntry[showA.id] = [seasonRow(123, 1, [first, second, third])];
    seasonsByEntry[showB.id] = [
      seasonRow(124, 1, [episodeRow(124, 1, "Cold Open")]),
    ];
    renderPage("tv-watching");
    const list = await screen.findByRole("region", { name: "Watching" });
    const markA = await within(list).findByRole("button", {
      name: "Mark S1E1 watched",
    });
    holdEpisodePosts = 1;
    fireEvent.click(markA);
    fireEvent.click(within(list).getByRole("button", { name: /Show B/ }));
    expect(
      within(list).getByRole("button", { name: "Mark S1E1 watched" })
    ).toBeDisabled();
    await releaseNextEpisodePost();
    const nextMark = await within(list).findByRole("button", {
      name: "Mark S1E2 watched",
    });
    expect(nextMark).toBeEnabled();
    expect(within(list).getByText("Season 1 · Ep 1 of 3")).toBeTruthy();
    fireEvent.click(nextMark);
    await waitFor(() => {
      expect(within(list).getByText("Season 1 · Ep 2 of 3")).toBeTruthy();
    });
    expect(screen.queryByText(CONFLICT_NOTICE)).toBeNull();
    expect(
      within(
        screen.getByRole("complementary", { name: "Selected title details" })
      ).getAllByText("Show B").length
    ).toBeGreaterThan(0);
  });

  it("shows a conflict for a closed show in the page notice", async () => {
    const episode = episodeRow(125, 1, "Alpha");
    const showA = tvEntry(125, "Show A", "watching", {
      version: 1,
      nextEpisode: {
        id: episode.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Alpha",
        airDate: "2024-01-01",
      },
    });
    const showB = tvEntry(126, "Show B", "watching");
    entries.push(showA, showB);
    seasonsByEntry[showA.id] = [seasonRow(125, 1, [episode])];
    seasonsByEntry[showB.id] = [
      seasonRow(126, 1, [episodeRow(126, 1, "Cold Open")]),
    ];
    renderPage("tv-watching");
    const list = await screen.findByRole("region", { name: "Watching" });
    fireEvent.click(
      await within(list).findByRole("button", { name: /Show B/ })
    );
    episodeStatus = 409;
    fireEvent.click(
      within(list).getByRole("button", { name: "Mark S1E1 watched" })
    );
    const alert = await screen.findByRole("alert");
    expect(alert.textContent).toContain(CONFLICT_NOTICE);
    const panel = screen.getByRole("complementary", {
      name: "Selected title details",
    });
    expect(within(panel).queryByRole("alert")).toBeNull();
    expect(within(panel).queryByText(CONFLICT_NOTICE)).toBeNull();
    expect(within(panel).getAllByText("Show B").length).toBeGreaterThan(0);
  });

  it("does not send a season rating queued behind a conflict", async () => {
    const episodes = [episodeRow(127, 1, "Pilot")];
    const entry = tvEntry(127, "Conflict Stars", "watching", { version: 1 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(127, 1, episodes)];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    const season = () => screen.getAllByRole("group", { name: "Rating" })[1]!;
    holdRatingPuts = 1;
    ratingConflictOnce = true;
    fireEvent.click(
      within(season()).getByRole("button", { name: "Rate 4 stars" })
    );
    fireEvent.click(
      within(season()).getByRole("button", { name: "Rate 2 stars" })
    );
    expect(filledStars(season())).toBe(2);
    await releaseNextRatingPut();
    expect(await screen.findByText(CONFLICT_NOTICE)).toBeTruthy();
    await waitFor(() => {
      const ratings = calls.filter(
        (call) =>
          call.method === "PUT" &&
          call.url.endsWith(`/entries/${entry.id}/seasons/1/rating`)
      );
      expect(ratings.map((call) => call.body?.rating)).toEqual([8]);
      expect(filledStars(season())).toBe(0);
    });
    expect(seasonsByEntry[entry.id]?.[0]?.rating ?? null).toBeNull();
  });

  it("loads no show and no episode or title queries on the import section", async () => {
    const entry = tvEntry(128, "Hidden Show", "watching");
    entry.title.detailFetched = false;
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(128, 1, [episodeRow(128, 1, "Pilot")]),
    ];
    renderPage("import");
    await screen.findByRole("button", { name: "Import Letterboxd export" });
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "GET" &&
            call.url.includes("/api/watching/entries?kind=")
        )
      ).toBe(true);
    });
    refetchOnFocus();
    expect(calls.some((call) => call.url.includes("/episodes"))).toBe(false);
    expect(calls.some((call) => call.url.includes("/titles/"))).toBe(false);
    expect(
      screen.queryByRole("complementary", { name: "Selected title details" })
    ).toBeNull();
  });

  function showStars() {
    return screen.getAllByRole("group", { name: "Rating" })[0]!;
  }

  it("drops a show rating, status, and like after a conflict instead of saving them later", async () => {
    const other = tvEntry(131, "Other Show", "watching");
    const entry = tvEntry(130, "Field Show", "watching", {
      rating: null,
      liked: false,
      version: 2,
    });
    entries.push(entry, other);
    seasonsByEntry[entry.id] = [
      seasonRow(130, 1, [episodeRow(130, 1, "Pilot")]),
    ];
    seasonsByEntry[other.id] = [
      seasonRow(131, 1, [episodeRow(131, 1, "Cold Open")]),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    conflict = true;
    fireEvent.click(
      within(showStars()).getByRole("button", { name: "Rate 4 stars" })
    );
    expect(await screen.findByText(CONFLICT_NOTICE)).toBeTruthy();
    await waitFor(() => {
      expect(filledStars(showStars())).toBe(0);
    });
    expect(screen.queryByText("Saving…")).toBeNull();
    conflict = false;
    const list = screen.getByRole("region", { name: "Watching" });
    const panel = screen.getByRole("complementary", {
      name: "Selected title details",
    });
    fireEvent.click(within(list).getByRole("button", { name: /Other Show/ }));
    await waitFor(() => {
      expect(within(panel).getAllByText("Other Show").length).toBeGreaterThan(
        0
      );
    });
    expect(
      calls.filter(
        (call) =>
          call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
      )
    ).toHaveLength(1);

    fireEvent.click(within(list).getByRole("button", { name: /Field Show/ }));
    await screen.findByRole("button", { name: "Mark season watched" });
    conflict = true;
    fireEvent.click(screen.getByRole("button", { name: "Finished" }));
    expect(await screen.findByText(CONFLICT_NOTICE)).toBeTruthy();
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Watching" })).toHaveAttribute(
        "aria-pressed",
        "true"
      );
    });
    conflict = false;
    fireEvent.click(within(list).getByRole("button", { name: /Other Show/ }));
    await waitFor(() => {
      expect(within(panel).getAllByText("Other Show").length).toBeGreaterThan(
        0
      );
    });
    expect(
      calls.filter(
        (call) =>
          call.method === "PATCH" &&
          call.url.endsWith(`/entries/${entry.id}`) &&
          call.body?.status === "finished"
      )
    ).toHaveLength(1);

    fireEvent.click(within(list).getByRole("button", { name: /Field Show/ }));
    await screen.findByRole("button", { name: "Like" });
    conflict = true;
    fireEvent.click(screen.getByRole("button", { name: "Like" }));
    expect(await screen.findByText(CONFLICT_NOTICE)).toBeTruthy();
    await waitFor(() => {
      expect(screen.getByRole("button", { name: "Like" })).toBeTruthy();
    });
    conflict = false;
    fireEvent.click(within(list).getByRole("button", { name: /Other Show/ }));
    await waitFor(() => {
      expect(within(panel).getAllByText("Other Show").length).toBeGreaterThan(
        0
      );
    });
    expect(
      calls.filter(
        (call) =>
          call.method === "PATCH" &&
          call.url.endsWith(`/entries/${entry.id}`) &&
          call.body?.liked === true
      )
    ).toHaveLength(1);
  });

  it("does not send a star queued behind an episode conflict", async () => {
    const episodes = [episodeRow(132, 1, "Pilot")];
    const entry = tvEntry(132, "Starred Late", "watching", {
      rating: null,
      version: 1,
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(132, 1, episodes)];
    renderPage("tv-watching");
    const box = await screen.findByRole("checkbox", { name: "Pilot" });
    holdEpisodePosts = 1;
    episodeStatus = 409;
    fireEvent.click(box);
    fireEvent.click(
      within(showStars()).getByRole("button", { name: "Rate 4 stars" })
    );
    expect(filledStars(showStars())).toBe(4);
    await releaseNextEpisodePost();
    expect(await screen.findByText(CONFLICT_NOTICE)).toBeTruthy();
    await waitFor(() => {
      expect(filledStars(showStars())).toBe(0);
    });
    expect(
      calls.some(
        (call) =>
          call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
      )
    ).toBe(false);
  });

  it("saves a rating and a like as separate patches after leaving mid-flight", async () => {
    const other = tvEntry(134, "Other Show", "watching");
    const entry = tvEntry(133, "Both Fields", "watching", {
      rating: null,
      liked: false,
      version: 1,
    });
    entries.push(entry, other);
    seasonsByEntry[entry.id] = [
      seasonRow(133, 1, [episodeRow(133, 1, "Pilot")]),
    ];
    seasonsByEntry[other.id] = [
      seasonRow(134, 1, [episodeRow(134, 1, "Cold Open")]),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    holdPatches = 1;
    fireEvent.click(
      within(showStars()).getByRole("button", { name: "Rate 4 stars" })
    );
    await waitFor(() => expect(releasePatch).toBeTruthy());
    const list = screen.getByRole("region", { name: "Watching" });
    fireEvent.click(within(list).getByRole("button", { name: /Other Show/ }));
    fireEvent.click(within(list).getByRole("button", { name: /Both Fields/ }));
    await screen.findByRole("button", { name: "Like" });
    fireEvent.click(screen.getByRole("button", { name: "Like" }));
    expect(screen.getByRole("button", { name: "Liked" })).toBeTruthy();
    releasePatch?.();
    await waitFor(() => {
      const patches = calls.filter(
        (call) =>
          call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
      );
      expect(patches.map((call) => call.body)).toEqual([
        { rating: 8, expectedVersion: 1 },
        { liked: true, expectedVersion: 2 },
      ]);
      expect(filledStars(showStars())).toBe(4);
      expect(screen.getByRole("button", { name: "Liked" })).toBeTruthy();
    });
  });

  it("keeps a rating that arrives while a like is still saving", async () => {
    const entry = tvEntry(135, "Fresh Rating", "watching", {
      rating: 10,
      liked: false,
      version: 3,
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(135, 1, [episodeRow(135, 1, "Pilot")]),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Like" });
    expect(filledStars(showStars())).toBe(5);
    holdPatches = 1;
    fireEvent.click(screen.getByRole("button", { name: "Like" }));
    await waitFor(() => expect(releasePatch).toBeTruthy());
    entry.rating = 4;
    refetchOnFocus();
    await waitFor(() => {
      expect(filledStars(showStars())).toBe(2);
    });
    releasePatch?.();
    await waitFor(() => {
      const patches = calls.filter(
        (call) =>
          call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
      );
      expect(patches.map((call) => call.body)).toEqual([
        { liked: true, expectedVersion: 3 },
      ]);
      expect(filledStars(showStars())).toBe(2);
      expect(screen.getByRole("button", { name: "Liked" })).toBeTruthy();
    });
  });

  it("sends at most two patches for five quick star clicks", async () => {
    const entry = tvEntry(136, "Many Stars", "watching", {
      rating: null,
      version: 1,
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(136, 1, [episodeRow(136, 1, "Pilot")]),
    ];
    renderPage("tv-watching");
    await screen.findByRole("button", { name: "Mark season watched" });
    holdPatches = 1;
    fireEvent.click(
      within(showStars()).getByRole("button", { name: "Rate 1 stars" })
    );
    await waitFor(() => expect(releasePatch).toBeTruthy());
    for (const name of [
      "Rate 2 stars",
      "Rate 3 stars",
      "Rate 4 stars",
      "Rate 5 stars",
    ]) {
      fireEvent.click(within(showStars()).getByRole("button", { name }));
    }
    expect(filledStars(showStars())).toBe(5);
    releasePatch?.();
    await waitFor(() => {
      const patches = calls.filter(
        (call) =>
          call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
      );
      expect(patches.length).toBeLessThanOrEqual(2);
      expect(patches.at(-1)?.body).toEqual({ rating: 10, expectedVersion: 2 });
      expect(filledStars(showStars())).toBe(5);
    });
  });

  it("dismisses a page notice, clears it on select, and hides it off the shelf and on import", async () => {
    const episode = episodeRow(137, 1, "Alpha");
    const showA = tvEntry(137, "Notice Show", "watching", {
      version: 1,
      nextEpisode: {
        id: episode.id,
        seasonNumber: 1,
        episodeNumber: 1,
        name: "Alpha",
        airDate: "2024-01-01",
      },
    });
    const showB = tvEntry(138, "Quiet Show", "watching");
    entries.push(showA, showB);
    seasonsByEntry[showA.id] = [seasonRow(137, 1, [episode])];
    seasonsByEntry[showB.id] = [
      seasonRow(138, 1, [episodeRow(138, 1, "Cold Open")]),
    ];
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false, refetchOnWindowFocus: false },
      },
    });
    const navigate = vi.fn();
    const view = render(
      <QueryClientProvider client={client}>
        <MoviesRouteView onNavigate={navigate} section="tv-watching" />
      </QueryClientProvider>
    );
    const list = await screen.findByRole("region", { name: "Watching" });
    fireEvent.click(
      await within(list).findByRole("button", { name: /Quiet Show/ })
    );
    episodeStatus = 409;
    fireEvent.click(
      within(list).getByRole("button", { name: "Mark S1E1 watched" })
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(CONFLICT_NOTICE);
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    await waitFor(() => {
      expect(screen.queryByText(CONFLICT_NOTICE)).toBeNull();
    });

    episodeStatus = 409;
    fireEvent.click(
      within(list).getByRole("button", { name: "Mark S1E1 watched" })
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(CONFLICT_NOTICE);
    fireEvent.click(within(list).getByRole("button", { name: /Notice Show/ }));
    await waitFor(() => {
      expect(screen.queryByRole("alert")).toBeNull();
    });

    fireEvent.click(within(list).getByRole("button", { name: /Quiet Show/ }));
    episodeStatus = 409;
    fireEvent.click(
      within(list).getByRole("button", { name: "Mark S1E1 watched" })
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(CONFLICT_NOTICE);
    entries = entries.filter((item) => item.id !== showA.id);
    refetchOnFocus();
    await waitFor(() => {
      expect(screen.queryByText(CONFLICT_NOTICE)).toBeNull();
    });

    episodeStatus = 200;
    entries.push(showA);
    refetchOnFocus();
    view.rerender(
      <QueryClientProvider client={client}>
        <MoviesRouteView onNavigate={navigate} section="tv-watching" />
      </QueryClientProvider>
    );
    const again = await screen.findByRole("region", { name: "Watching" });
    fireEvent.click(
      await within(again).findByRole("button", { name: /Quiet Show/ })
    );
    episodeStatus = 409;
    fireEvent.click(
      await within(again).findByRole("button", { name: "Mark S1E1 watched" })
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(CONFLICT_NOTICE);
    view.rerender(
      <QueryClientProvider client={client}>
        <MoviesRouteView onNavigate={navigate} section="import" />
      </QueryClientProvider>
    );
    await screen.findByRole("button", { name: "Import Letterboxd export" });
    expect(screen.queryByText(CONFLICT_NOTICE)).toBeNull();
  });

  it("ticks on the same session after the page remounts mid-save", async () => {
    const episodes = [episodeRow(139, 1, "Pilot")];
    const entry = tvEntry(139, "Remount Show", "watching", {
      rating: null,
      version: 1,
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(139, 1, episodes)];
    const client = new QueryClient({
      defaultOptions: {
        queries: { retry: false, refetchOnWindowFocus: false },
      },
    });
    const navigate = vi.fn();
    const tree = (
      <QueryClientProvider client={client}>
        <MoviesRouteView onNavigate={navigate} section="tv-watching" />
      </QueryClientProvider>
    );
    const first = render(tree);
    await screen.findByRole("button", { name: "Mark season watched" });
    holdPatches = 1;
    fireEvent.click(
      within(showStars()).getByRole("button", { name: "Rate 4 stars" })
    );
    await waitFor(() => expect(releasePatch).toBeTruthy());
    first.unmount();
    render(tree);
    fireEvent.click(await screen.findByRole("checkbox", { name: "Pilot" }));
    releasePatch?.();
    await waitFor(() => {
      const marks = calls.filter(
        (call) =>
          call.method === "POST" && call.body?.episodeId === episodes[0]!.id
      );
      expect(marks.at(-1)?.body?.expectedVersion).toBe(2);
    });
    expect(screen.queryByText(CONFLICT_NOTICE)).toBeNull();
  });

  it("does not navigate when a status response arrives after the page unmounts", async () => {
    const entry = tvEntry(140, "Leaving Page", "watching", { version: 1 });
    entries.push(entry);
    seasonsByEntry[entry.id] = [
      seasonRow(140, 1, [episodeRow(140, 1, "Pilot")]),
    ];
    const { navigate, unmount } = renderPage("tv-watching");
    // Not the section of that name, which has no count while it loads.
    const finished = await within(
      screen.getByRole("complementary", { name: "Selected title details" })
    ).findByRole("button", { name: "Finished" });
    holdPatches = 1;
    fireEvent.click(finished);
    await waitFor(() => expect(releasePatch).toBeTruthy());
    unmount();
    releasePatch?.();
    await waitFor(() => {
      expect(
        calls.some(
          (call) =>
            call.method === "PATCH" &&
            call.url.endsWith(`/entries/${entry.id}`) &&
            call.body?.status === "finished"
        )
      ).toBe(true);
    });
    expect(navigate).not.toHaveBeenCalled();
  });

  it("says so when a star sent while the page hides is refused", async () => {
    const episodes = [episodeRow(142, 1, "Pilot")];
    const entry = tvEntry(142, "Refused Show", "watching", {
      rating: null,
      version: 4,
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(142, 1, episodes)];
    renderPage("tv-watching");
    const box = await screen.findByRole("checkbox", { name: "Pilot" });
    holdEpisodePosts = 1;
    fireEvent.click(box);
    fireEvent.click(
      within(showStars()).getByRole("button", { name: "Rate 3 stars" })
    );
    entryPatchDown = true;
    fireEvent(window, new Event("pagehide"));
    expect(
      (await screen.findAllByText("Your last change was not saved. Try again."))
        .length
    ).toBeGreaterThan(0);
    // The tick that was under way is saved, which says nothing of the star.
    await releaseNextEpisodePost();
    await new Promise((resolve) => setTimeout(resolve, 50));
    expect(
      screen.getAllByText("Your last change was not saved. Try again.").length
    ).toBeGreaterThan(0);
  });

  it.each([
    ["saved", false, null, 3],
    ["not saved", false, "Your last change was not saved. Try again.", 0],
    [
      "saved",
      true,
      "Couldn't tell whether your last change was saved. Check it when you're back online.",
      0,
    ],
  ] as const)(
    "looks at the show when a star sent while the page hides gets no answer (%s, still offline: %s)",
    async (outcome, offline, says, stars) => {
      const episodes = [episodeRow(143, 1, "Pilot")];
      const entry = tvEntry(143, "Suspended Show", "watching", {
        rating: null,
        version: 4,
      });
      entries.push(entry);
      seasonsByEntry[entry.id] = [seasonRow(143, 1, episodes)];
      renderPage("tv-watching");
      const box = await screen.findByRole("checkbox", { name: "Pilot" });
      holdEpisodePosts = 1;
      fireEvent.click(box);
      fireEvent.click(
        within(showStars()).getByRole("button", { name: "Rate 3 stars" })
      );
      entryPatchLost = outcome;
      entryReadDown = offline;
      const reads = () =>
        calls.filter(
          (call) =>
            call.method === "GET" && call.url.endsWith(`/entries/${entry.id}`)
        ).length;
      const before = reads();
      fireEvent(window, new Event("pagehide"));
      await waitFor(() => expect(reads()).toBeGreaterThan(before));
      if (says) {
        expect((await screen.findAllByText(says)).length).toBeGreaterThan(0);
      } else {
        await new Promise((resolve) => setTimeout(resolve, 50));
        expect(screen.queryByText(/not saved|Couldn't tell/)).toBeNull();
      }
      await waitFor(() => expect(filledStars(showStars())).toBe(stars));
      await releaseNextEpisodePost();
    }
  );

  it("does not say that a watch failed when no answer came back", async () => {
    renderPage();
    await screen.findByRole("button", { name: "Diary & Overview 6" });
    fireEvent.click(screen.getAllByRole("button", { name: "Log a watch" })[0]!);
    fireEvent.change(screen.getByLabelText("Film (TMDB catalog)"), {
      target: { value: "Dune" },
    });
    fireEvent.click(await screen.findByRole("button", { name: /Dune/ }));
    logPostLost = true;
    const diaryReads = () =>
      calls.filter((call) => call.url.includes("/api/watching/diary")).length;
    const before = diaryReads();
    fireEvent.click(screen.getByRole("button", { name: "Save watch" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Couldn't tell whether this watch was saved: the connection dropped. Check your diary before you save it again."
    );
    await waitFor(() => expect(diaryReads()).toBeGreaterThan(before));
  });

  it("sends a pending star with keepalive when the page hides during a tick", async () => {
    const episodes = [episodeRow(141, 1, "Pilot")];
    const entry = tvEntry(141, "Hide Show", "watching", {
      rating: null,
      version: 4,
    });
    entries.push(entry);
    seasonsByEntry[entry.id] = [seasonRow(141, 1, episodes)];
    renderPage("tv-watching");
    const box = await screen.findByRole("checkbox", { name: "Pilot" });
    holdEpisodePosts = 1;
    fireEvent.click(box);
    fireEvent.click(
      within(showStars()).getByRole("button", { name: "Rate 3 stars" })
    );
    fireEvent(window, new Event("pagehide"));
    await waitFor(() => {
      expect(
        calls.find(
          (call) =>
            call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
        )
      ).toMatchObject({
        keepalive: true,
        body: { rating: 6, expectedVersion: 4 },
      });
    });
    await releaseNextEpisodePost();
    await waitFor(() => {
      expect(
        calls.filter(
          (call) =>
            call.method === "PATCH" && call.url.endsWith(`/entries/${entry.id}`)
        )
      ).toHaveLength(1);
    });
  });
});

function tvEntry(
  n: number,
  title: string,
  status: string,
  extras: Partial<WatchEntry> = {}
): WatchEntry {
  const made = summary(n, title, 2022, "A Creator");
  made.summary.kind = "tv";
  return entryOf(n, made.summary, status, {
    kind: "tv",
    rating: 10,
    version: 1,
    seasonRatings: [],
    progress: null,
    nextEpisode: null,
    ...extras,
  });
}

function episodeRow(
  show: number,
  episodeNumber: number,
  name: string,
  extras: Partial<WatchEpisode> = {}
): WatchEpisode {
  const airDate = "airDate" in extras ? (extras.airDate ?? null) : "2024-01-01";
  const today = new Date().toISOString().slice(0, 10);
  const aired = extras.aired ?? (airDate == null || airDate <= today);
  return {
    id: id(show * 10 + episodeNumber, 5),
    tmdbId: null,
    episodeNumber,
    name,
    airDate,
    runtimeMinutes: 40,
    watched: false,
    watchedOn: null,
    ...extras,
    aired,
  };
}

function filledStars(group: HTMLElement): number {
  return [...group.querySelectorAll("path")].filter(
    (path) => path.getAttribute("fill") === "var(--chart-3)"
  ).length;
}

function refetchOnFocus() {
  focusManager.setFocused(false);
  focusManager.setFocused(true);
}

function seasonRow(
  show: number,
  seasonNumber: number,
  episodes: WatchEpisode[],
  extras: Partial<WatchSeason> = {}
): WatchSeason {
  return {
    id: id(show * 10 + seasonNumber, 6),
    tmdbId: null,
    seasonNumber,
    name: seasonNumber === 0 ? "Specials" : `Season ${seasonNumber}`,
    airDate: null,
    episodeCount: episodes.length,
    posterPath: null,
    posterUrl: null,
    rating: null,
    ratingVersion: null,
    episodes,
    ...extras,
  };
}

import { describe, expect, it } from "vitest";
import { localCalendarDay } from "@/lib/datetime";
import {
  applyEpisodeOps,
  episodeMarkBody,
  applyFieldOps,
  type EpisodeOp,
  type FieldOp,
  type WatchEntry,
  type WatchEpisode,
  type WatchSeason,
} from "./model";

function episode(
  id: string,
  episodeNumber: number,
  aired: boolean,
  watched = false
): WatchEpisode {
  return {
    id,
    tmdbId: null,
    episodeNumber,
    name: id,
    airDate: aired ? "2024-01-01" : null,
    runtimeMinutes: null,
    watched,
    watchedOn: watched ? "2024-01-02" : null,
    aired,
  };
}

function season(
  seasonNumber: number,
  episodes: WatchEpisode[],
  rating: number | null = null
): WatchSeason {
  return {
    id: `season-${seasonNumber}`,
    tmdbId: null,
    seasonNumber,
    name: `Season ${seasonNumber}`,
    airDate: null,
    episodeCount: episodes.length,
    posterPath: null,
    posterUrl: null,
    rating,
    ratingVersion: rating == null ? null : 1,
    episodes,
  };
}

function watchedIds(seasons: WatchSeason[]): string[] {
  return seasons
    .flatMap((item) => item.episodes)
    .filter((item) => item.watched)
    .map((item) => item.id);
}

describe("applyEpisodeOps", () => {
  const seasons = [
    season(1, [
      episode("e1", 1, true),
      episode("e2", 2, true),
      episode("e3", 3, false),
    ]),
    season(2, [episode("e4", 1, true)]),
  ];

  it("paints ticks and unticks in order", () => {
    const ops: EpisodeOp[] = [
      { token: "1", kind: "tick", target: "e1" },
      { token: "2", kind: "untick", target: "e1" },
      { token: "3", kind: "tick", target: "e1" },
      { token: "4", kind: "tick", target: "e2" },
    ];
    const painted = applyEpisodeOps(seasons, ops, "2026-12-14");
    expect(watchedIds(painted)).toEqual(["e1", "e2"]);
    expect(
      painted[0]?.episodes.find((item) => item.id === "e1")?.watchedOn
    ).toBe("2026-12-14");
    const unticked = applyEpisodeOps(
      painted,
      [{ token: "5", kind: "untick", target: "e2" }],
      "2026-12-14"
    );
    expect(watchedIds(unticked)).toEqual(["e1"]);
  });

  it("marks aired episodes for a season and up to a point", () => {
    const painted = applyEpisodeOps(
      seasons,
      [
        { token: "1", kind: "season", target: 1, watchedOn: null },
        {
          token: "2",
          kind: "upTo",
          target: { seasonNumber: 2, episodeNumber: 1 },
          watchedOn: "2020-05-06",
        },
      ],
      "2026-12-14"
    );
    expect(watchedIds(painted)).toEqual(["e1", "e2", "e4"]);
    // The later mark dates only what the first one left.
    expect(
      painted.flatMap((item) => item.episodes.map((one) => one.watchedOn))
    ).toEqual([null, null, null, "2020-05-06"]);
  });

  it("paints the viewer's own day on a new tick, and keeps a stored one", () => {
    const today = localCalendarDay(
      new Date("2026-12-15T03:34:00.000Z"),
      "America/New_York"
    );
    const painted = applyEpisodeOps(
      [
        season(1, [episode("e1", 1, true, true), episode("e2", 2, true)]),
        season(2, [episode("e4", 1, true)]),
      ],
      [
        { token: "1", kind: "season", target: 1, watchedOn: today },
        { token: "2", kind: "tick", target: "e4" },
      ],
      today
    );
    expect(painted[0]?.episodes.map((item) => item.watchedOn)).toEqual([
      "2024-01-02",
      "2026-12-14",
    ]);
    expect(painted[1]?.episodes[0]?.watchedOn).toBe("2026-12-14");
  });

  it("lets the last season rating win, including a clear", () => {
    const painted = applyEpisodeOps(seasons, [
      { token: "1", kind: "rating", target: 1, value: 4 },
      { token: "2", kind: "rating", target: 1, value: 2 },
    ]);
    expect(painted[0]?.rating).toBe(4);
    const cleared = applyEpisodeOps(painted, [
      { token: "3", kind: "rating", target: 1, value: null },
    ]);
    expect(cleared[0]?.rating).toBeNull();
  });
});

describe("episodeMarkBody", () => {
  // 10:34 PM on Monday Dec 14 in New York; 03:34 on Dec 15 in UTC.
  const lateEvening = new Date("2026-12-15T03:34:00.000Z");
  // 12:30 AM on Tuesday Dec 15 in New York.
  const afterMidnight = new Date("2026-12-15T05:30:00.000Z");

  it("sends the viewer's calendar day with a watched mark", () => {
    const today = localCalendarDay(lateEvening, "America/New_York");
    expect(episodeMarkBody({ watched: true, episodeId: "e1" }, today)).toEqual({
      watched: true,
      episodeId: "e1",
      watchedOn: "2026-12-14",
    });
    expect(
      episodeMarkBody(
        { watched: true, seasonNumber: 1 },
        localCalendarDay(afterMidnight, "America/New_York")
      )
    ).toEqual({ watched: true, seasonNumber: 1, watchedOn: "2026-12-15" });
  });

  it("keeps the date a mark was given, or that it has none", () => {
    const season = { watched: true, seasonNumber: 1 };
    expect(
      episodeMarkBody({ ...season, watchedOn: null }, "2026-12-14").watchedOn
    ).toBeNull();
    expect(
      episodeMarkBody({ ...season, watchedOn: "2020-05-06" }, "2026-12-14")
        .watchedOn
    ).toBe("2020-05-06");
  });

  it("sends no date with an unwatch", () => {
    expect(
      episodeMarkBody({ watched: false, episodeId: "e1" }, "2026-12-14")
    ).toEqual({ watched: false, episodeId: "e1" });
  });

  it("defaults to the runtime's local day, never the UTC one", () => {
    expect(episodeMarkBody({ watched: true }).watchedOn).toBe(
      localCalendarDay()
    );
  });
});

describe("applyFieldOps", () => {
  const entry = {
    id: "show",
    kind: "tv",
    status: "watching",
    rating: 8,
    liked: false,
    favouritePosition: null,
    importSource: null,
    version: 3,
    title: { id: "title", title: "Show" },
    lastWatchedOn: null,
    logCount: 1,
  } as WatchEntry;

  it("paints status, show rating, and like, with the last write winning", () => {
    const ops: FieldOp[] = [
      { token: "1", kind: "rating", value: 4 },
      { token: "2", kind: "liked", value: true },
      { token: "3", kind: "status", value: "paused" },
      { token: "4", kind: "rating", value: 10 },
    ];
    expect(applyFieldOps(entry, ops)).toMatchObject({
      status: "paused",
      rating: 10,
      liked: true,
      version: 3,
    });
    expect(applyFieldOps(entry, [])).toBe(entry);
  });
});

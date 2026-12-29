import { describe, expect, it } from "vitest";
import {
  bookStars,
  compareUpdates,
  episodeRangeLabel,
  type FeedUpdate,
  finishNamesDay,
  groupEpisodePlays,
  updateDayInWindow,
  updatesSince,
  watchSection,
  watchStars,
} from "./media-updates";

describe("episodeRangeLabel", () => {
  it("names one episode", () => {
    expect(episodeRangeLabel([{ seasonNumber: 2, episodeNumber: 5 }])).toBe(
      "S2 E5"
    );
  });

  it("names a run inside one season, in any order", () => {
    expect(
      episodeRangeLabel([
        { seasonNumber: 2, episodeNumber: 3 },
        { seasonNumber: 2, episodeNumber: 1 },
        { seasonNumber: 2, episodeNumber: 2 },
      ])
    ).toBe("S2 E1–E3");
  });

  it("names the season when the episodes skip around", () => {
    expect(
      episodeRangeLabel([
        { seasonNumber: 1, episodeNumber: 1 },
        { seasonNumber: 1, episodeNumber: 4 },
      ])
    ).toBe("Season 1");
  });

  it("spans seasons first to last", () => {
    expect(
      episodeRangeLabel([
        { seasonNumber: 2, episodeNumber: 2 },
        { seasonNumber: 1, episodeNumber: 9 },
        { seasonNumber: 2, episodeNumber: 1 },
      ])
    ).toBe("S1 E9 – S2 E2");
  });

  it("is empty with no episodes", () => {
    expect(episodeRangeLabel([])).toBe("");
  });
});

describe("groupEpisodePlays", () => {
  const play = (
    entryId: string,
    watchedOn: string,
    episodeNumber: number,
    minute: number
  ) => ({
    entryId,
    watchedOn,
    seasonNumber: 1,
    episodeNumber,
    createdAt: new Date(Date.UTC(2026, 11, 14, 20, minute)),
  });

  it("makes one group per show per day, so a binge is one item", () => {
    const groups = groupEpisodePlays([
      play("severance", "2026-12-14", 1, 0),
      play("severance", "2026-12-14", 2, 50),
      play("severance", "2026-12-14", 3, 40),
      play("severance", "2026-12-13", 9, 0),
      play("andor", "2026-12-14", 1, 10),
    ]);
    expect(groups.map((group) => [group.key, group.plays.length])).toEqual([
      ["severance:2026-12-14", 3],
      ["severance:2026-12-13", 1],
      ["andor:2026-12-14", 1],
    ]);
    expect(groups[0].latest.toISOString()).toBe("2026-12-14T20:50:00.000Z");
  });
});

describe("ratings", () => {
  it("turns 1 to 10 watch ratings into stars", () => {
    expect(watchStars(9)).toBe(4.5);
    expect(watchStars(null)).toBeNull();
  });

  it("reads book ratings from numeric text", () => {
    expect(bookStars("4.5")).toBe(4.5);
    expect(bookStars(null)).toBeNull();
    expect(bookStars("0")).toBeNull();
  });
});

describe("finishNamesDay", () => {
  it("keeps day-level finishes and drops month or year ones", () => {
    expect(finishNamesDay(null)).toBe(true);
    expect(finishNamesDay(0)).toBe(true);
    expect(finishNamesDay(1)).toBe(true);
    expect(finishNamesDay(2)).toBe(false);
    expect(finishNamesDay(3)).toBe(false);
  });
});

describe("watchSection", () => {
  it("opens films in the diary and shows by their shelf", () => {
    expect(watchSection("movie", "watched")).toBe("diary");
    expect(watchSection("tv", "watching")).toBe("tv-watching");
    expect(watchSection("tv", "paused")).toBe("tv-watching");
    expect(watchSection("tv", "finished")).toBe("tv-finished");
    expect(watchSection("tv", "dropped")).toBe("tv-finished");
    expect(watchSection("tv", "watchlist")).toBe("tv-watchlist");
  });
});

describe("updatesSince", () => {
  it("has no floor when every activity is on the page", () => {
    expect(updatesSince(["2026-12-10T12:00:00.000Z"], false)).toBeNull();
  });

  it("stops a day before the oldest activity shown when more remain", () => {
    expect(
      updatesSince(
        [
          "2026-12-14T07:30:00.000Z",
          null,
          new Date("2026-12-08T18:00:00.000Z"),
        ],
        true
      )
    ).toBe("2026-12-07");
  });

  it("has no floor when no activity has a time", () => {
    expect(updatesSince([null], true)).toBeNull();
  });
});

describe("updateDayInWindow", () => {
  it("keeps a day on the page whose window covers it", () => {
    expect(updateDayInWindow("2026-12-10", "2026-12-07", null)).toBe(true);
    expect(updateDayInWindow("2026-12-06", "2026-12-07", null)).toBe(false);
    expect(updateDayInWindow("2026-12-07", null, "2026-12-07")).toBe(false);
    expect(updateDayInWindow("2026-12-06", null, "2026-12-07")).toBe(true);
    expect(updateDayInWindow("2026-12-06", "2026-12-01", "2026-12-07")).toBe(
      true
    );
  });
});

describe("compareUpdates", () => {
  const update = (id: string, day: string, sortAt: string) =>
    ({ id, day, sortAt }) as FeedUpdate;

  it("puts newer days first, then newer records within a day", () => {
    const sorted = [
      update("a", "2026-12-12", "2026-12-14T09:00:00.000Z"),
      update("b", "2026-12-14", "2026-12-14T08:00:00.000Z"),
      update("c", "2026-12-14", "2026-12-14T21:00:00.000Z"),
    ].sort(compareUpdates);
    expect(sorted.map((row) => row.id)).toEqual(["c", "b", "a"]);
  });
});

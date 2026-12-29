import { describe, expect, it } from "vitest";
import { feedDaySummary, mergeFeedEntries } from "./feed-entries";
import { groupFeedByDay } from "./group-by-day";
import type { FeedUpdateView } from "./media-updates";

// Local wall-clock instants, so the test passes in any time zone.
function at(day: number, hour: number, minute = 0) {
  return new Date(2026, 11, day, hour, minute).toISOString();
}

const NOW = new Date(2026, 11, 14, 16, 30);

function film(id: string, day: string, sortAt: string): FeedUpdateView {
  return {
    type: "watch",
    event: "logged",
    id,
    day,
    sortAt,
    entryId: `entry-${id}`,
    kind: "movie",
    section: "diary",
    title: id,
    year: 2024,
    posterUrl: null,
    rating: 4,
    liked: false,
    rewatch: false,
    review: null,
    seasonNumber: null,
    episodeCount: 0,
    episodeLabel: null,
    userId: "me",
    authorName: "Cameron",
    authorUsername: "cameron",
    authorAvatarUrl: null,
    likesCount: 0,
    commentsCount: 0,
    didUserLike: false,
  };
}

function playlist(id: string, day: string, sortAt: string): FeedUpdateView {
  return {
    type: "playlist",
    event: "added",
    id,
    day,
    sortAt,
    playlist: {
      id: "list",
      name: "Road",
      url: "https://open.spotify.com/playlist/list",
      image: null,
    },
    songCount: 1,
    songs: [],
    expiresAt: Number.MAX_SAFE_INTEGER,
    userId: "me",
    authorName: "Cameron",
    authorUsername: "cameron",
    authorAvatarUrl: null,
    likesCount: 0,
    commentsCount: 0,
    didUserLike: false,
  };
}

describe("mergeFeedEntries with groupFeedByDay", () => {
  it("places a playlist update on the viewer's own day of its last song, like an activity", () => {
    // 11:30 PM local on the 14th. The server's day (a UTC day, or another
    // zone's) may already say the 15th; the page goes by the instant.
    const days = groupFeedByDay(
      mergeFeedEntries(
        [{ id: "run", startTime: at(14, 7) }],
        [playlist("spotify-playlist:x", "2026-12-15", at(14, 23, 30))]
      ),
      NOW
    );
    expect(
      days.map((day) => [day.key, day.items.map((entry) => entry.key)])
    ).toEqual([["2026-12-14", ["spotify-playlist:x", "activity:run"]]]);
  });

  it("puts updates on their own calendar day between activities", () => {
    const activities = [
      { id: "run", startTime: at(14, 7, 30) },
      { id: "ride", startTime: at(12, 9) },
    ];
    const updates = [
      // Logged tonight, so it sorts above this morning's run.
      film("dune", "2026-12-14", at(14, 21)),
      // Watched on the 13th but logged on the 14th: it stays on the 13th.
      film("heat", "2026-12-13", at(14, 8)),
    ];
    const days = groupFeedByDay(mergeFeedEntries(activities, updates), NOW);
    expect(
      days.map((day) => [day.key, day.items.map((entry) => entry.key)])
    ).toEqual([
      ["2026-12-14", ["dune", "activity:run"]],
      ["2026-12-13", ["heat"]],
      ["2026-12-12", ["activity:ride"]],
    ]);
  });

  it("keeps activities alone when there are no updates", () => {
    const entries = mergeFeedEntries([{ id: "run", startTime: at(14, 7) }]);
    expect(entries).toHaveLength(1);
    expect(entries[0]).toMatchObject({ type: "activity", key: "activity:run" });
  });
});

describe("feedDaySummary", () => {
  it("counts activities and updates separately", () => {
    expect(feedDaySummary([{ type: "activity" }])).toBe("1 activity");
    expect(feedDaySummary([{ type: "activity" }, { type: "activity" }])).toBe(
      "2 activities"
    );
    expect(feedDaySummary([{ type: "update" }])).toBe("1 update");
    expect(
      feedDaySummary([
        { type: "activity" },
        { type: "update" },
        { type: "update" },
      ])
    ).toBe("1 activity · 2 updates");
  });
});

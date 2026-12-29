import { describe, expect, it } from "vitest";
import {
  showProgress,
  statusAfterEpisodeChange,
  type ProgressEpisode,
} from "@/lib/watching/progress";

const today = "2026-06-01";

function episode(
  season: number,
  number: number,
  airDate: string | null,
  watched: boolean
): ProgressEpisode {
  return {
    id: `${season}-${number}`,
    seasonNumber: season,
    episodeNumber: number,
    name: `S${season}E${number}`,
    airDate,
    watched,
  };
}

describe("show progress", () => {
  const episodes = [
    episode(0, 1, "2026-01-01", true),
    episode(1, 1, "2026-05-01", true),
    episode(1, 2, "2026-05-08", false),
    episode(1, 3, "2026-07-01", false),
    episode(2, 1, "2026-05-20", false),
  ];

  it("counts aired non-special episodes and skips specials and the future", () => {
    const progress = showProgress(episodes, today);
    expect(progress.watched).toBe(1);
    expect(progress.aired).toBe(3);
    expect(progress.seasons).toEqual([
      { seasonNumber: 1, watched: 1, aired: 2 },
      { seasonNumber: 2, watched: 0, aired: 1 },
    ]);
    expect(progress.nextEpisode).toMatchObject({
      seasonNumber: 1,
      episodeNumber: 2,
    });
    expect(progress.upcomingEpisode).toEqual({
      seasonNumber: 1,
      episodeNumber: 3,
      airDate: "2026-07-01",
    });
  });

  it("moves the first watched episode to watching, then finishes an ended show", () => {
    expect(
      statusAfterEpisodeChange({
        status: "watchlist",
        anyWatched: true,
        progress: showProgress(episodes, today),
        showEnded: false,
      })
    ).toBe("watching");

    const finishedEpisodes = episodes.map((row) =>
      row.seasonNumber === 0 || row.airDate == null || row.airDate > today
        ? row
        : { ...row, watched: true }
    );
    const progress = showProgress(finishedEpisodes, today);
    expect(
      statusAfterEpisodeChange({
        status: "watching",
        anyWatched: true,
        progress,
        showEnded: true,
      })
    ).toBe("finished");
    expect(
      statusAfterEpisodeChange({
        status: "dropped",
        anyWatched: true,
        progress,
        showEnded: true,
      })
    ).toBe("dropped");
    expect(
      statusAfterEpisodeChange({
        status: "finished",
        anyWatched: true,
        progress: showProgress(episodes, today),
        showEnded: true,
      })
    ).toBe("watching");
  });
});

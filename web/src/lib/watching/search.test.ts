import { describe, expect, it } from "vitest";
import { mergeSearchHits } from "@/lib/watching/search";

describe("search de-duplication", () => {
  it("keeps the stored row when TMDB returns the same title", () => {
    const local = {
      kind: "movie" as const,
      tmdbId: 11,
      title: "Dune",
    };
    const remoteOnly = {
      kind: "tv" as const,
      tmdbId: 22,
      title: "Dune: Prophecy",
    };
    const stored = new Map<
      string,
      { kind: "movie" | "tv"; tmdbId: number; title: string }
    >([
      ["movie:11", local],
      ["tv:22", remoteOnly],
    ]);
    expect(
      mergeSearchHits(
        [
          { kind: "movie", tmdbId: 11 },
          { kind: "tv", tmdbId: 22 },
        ],
        stored,
        [local, { kind: "movie", tmdbId: 11, title: "should not repeat" }]
      )
    ).toEqual([local, remoteOnly]);
  });
});

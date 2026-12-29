import { describe, expect, it } from "vitest";
import {
  githubWeekUpdateKey,
  parseUpdateKey,
  playlistUpdateKey,
  UPDATE_KEY_MAX_LENGTH,
  updateKeyPath,
} from "./update-key";

const id = "0b7c2f4e-9d1a-4c3b-8e5f-1a2b3c4d5e6f";

describe("parseUpdateKey", () => {
  it("reads the Feed update ids", () => {
    expect(parseUpdateKey(`book:${id}:started`)).toEqual({
      kind: "book",
      sessionId: id,
      event: "started",
    });
    expect(parseUpdateKey(`book:${id}:finished`)).toEqual({
      kind: "book",
      sessionId: id,
      event: "finished",
    });
    expect(parseUpdateKey(`watch-log:${id}`)).toEqual({
      kind: "watch-log",
      logId: id,
    });
    expect(parseUpdateKey(`watch-episodes:${id}:2026-12-14`)).toEqual({
      kind: "watch-episodes",
      entryId: id,
      day: "2026-12-14",
    });
    expect(parseUpdateKey(playlistUpdateKey(id))).toEqual({
      kind: "spotify-playlist",
      updateId: id,
    });
    expect(parseUpdateKey(githubWeekUpdateKey(id, "2026-12-14"))).toEqual({
      kind: "github-week",
      accountId: id,
      monday: "2026-12-14",
    });
  });

  it("refuses anything else", () => {
    for (const value of [
      undefined,
      null,
      42,
      "",
      `book:${id}`,
      `book:${id}:reading`,
      `book:${id.toUpperCase()}:started`,
      `book:${id}:started `,
      ` watch-log:${id}`,
      `watch-log:${id}:extra`,
      `watch-log:not-a-uuid`,
      `watch-episodes:${id}`,
      `watch-episodes:${id}:2026-02-30`,
      `watch-episodes:${id}:2026-12-14T00:00`,
      `activity:${id}`,
      `book:${id}:started%00`,
      `spotify-playlist:${id}:2026-12-14`,
      "spotify-playlist:37i9dQZF1DXcBWIGoYBM5M",
      `spotify-playlist:${id.toUpperCase()}`,
      "x".repeat(UPDATE_KEY_MAX_LENGTH + 1),
      `github-week:${id}:2026-12-15`,
      `github-week:${id}:2026-12-14:extra`,
      `github-week:octocat:2026-12-14`,
      `github-week:${id}`,
    ]) {
      expect(parseUpdateKey(value)).toBeNull();
    }
  });

  it("fits the longest key exactly", () => {
    expect(`watch-episodes:${id}:2026-12-14`).toHaveLength(
      UPDATE_KEY_MAX_LENGTH
    );
    expect(playlistUpdateKey(id).length).toBeLessThanOrEqual(
      UPDATE_KEY_MAX_LENGTH
    );
  });
});

describe("updateKeyPath", () => {
  it("escapes the colons for the URL", () => {
    expect(updateKeyPath(`watch-log:${id}`)).toBe(
      `/api/feed/updates/watch-log%3A${id}`
    );
  });
});

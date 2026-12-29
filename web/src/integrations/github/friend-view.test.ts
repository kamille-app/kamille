import { describe, expect, it } from "vitest";
import {
  endOfLocalDay,
  githubWeekLabel,
  githubWeekLine,
  profileGithubLine,
  weekEndedAfterConnect,
  weekIsComplete,
} from "./friend-view";

const emptyCounts = () => ({
  commits: 0,
  prsOpened: 0,
  prsMerged: 0,
  prsClosed: 0,
  reviews: 0,
  comments: 0,
  issuesOpened: 0,
});

describe("profileGithubLine", () => {
  it("names this week and the last 30 days", () => {
    expect(
      profileGithubLine({
        week: { ...emptyCounts(), commits: 12, prsMerged: 5 },
        last30Days: { ...emptyCounts(), commits: 148 },
      })
    ).toBe(
      "GitHub · 12 commits, 5 pull requests merged this week · 148 contributions in the last 30 days"
    );
  });

  it("hides an empty period", () => {
    expect(
      profileGithubLine({
        week: emptyCounts(),
        last30Days: emptyCounts(),
      })
    ).toBeNull();
  });
});

describe("githubWeekLine", () => {
  it("leaves out kinds that are zero, including closed pull requests", () => {
    expect(
      githubWeekLine({
        ...emptyCounts(),
        commits: 3,
        prsClosed: 2,
        reviews: 1,
      })
    ).toBe("3 commits, 1 review");
  });
});

describe("week rules", () => {
  it("treats a week as over on the following Monday", () => {
    expect(weekIsComplete("2026-12-07", "2026-12-13")).toBe(false);
    expect(weekIsComplete("2026-12-07", "2026-12-14")).toBe(true);
  });

  it("keeps a week that ended before GitHub was connected off the Feed", () => {
    const connected = new Date("2026-12-10T15:00:00.000Z");
    expect(weekEndedAfterConnect("2026-11-30", connected, "UTC")).toBe(false);
    expect(weekEndedAfterConnect("2026-12-07", connected, "UTC")).toBe(true);
  });
});

describe("githubWeekLabel", () => {
  it("names a week inside one month", () => {
    expect(githubWeekLabel("2026-12-07")).toBe("GitHub · Dec 7–13");
  });

  it("names a week that crosses a month", () => {
    expect(githubWeekLabel("2026-11-30")).toBe("GitHub · Nov 30–Dec 6");
  });

  it("names a week that crosses a year", () => {
    expect(githubWeekLabel("2025-12-29")).toBe(
      "GitHub · Dec 29, 2025–Jan 4, 2026"
    );
  });
});

describe("endOfLocalDay", () => {
  it("is the last millisecond of Sunday in the owner's zone", () => {
    expect(
      endOfLocalDay("2026-12-13", "America/Los_Angeles").toISOString()
    ).toBe("2026-12-14T07:59:59.999Z");
  });
});

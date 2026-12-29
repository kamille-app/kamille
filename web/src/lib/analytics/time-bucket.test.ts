import { describe, expect, it } from "vitest";
import {
  activityBucketSql,
  resolveAnalyticsTimeZone,
  resolveViewerZone,
} from "./time-bucket";

describe("analytics time buckets", () => {
  it("shifts a UTC timestamp into the viewer zone before truncating", () => {
    expect(activityBucketSql("start_time", "day", "America/New_York")).toBe(
      `DATE_TRUNC('day', ("start_time" AT TIME ZONE 'UTC') AT TIME ZONE 'America/New_York')::text`
    );
  });

  it("prefers a saved timezone, then the browser, then UTC", () => {
    expect(
      resolveAnalyticsTimeZone({
        preferred: "America/Los_Angeles",
        requested: "America/New_York",
      })
    ).toBe("America/Los_Angeles");
    expect(
      resolveAnalyticsTimeZone({
        preferred: null,
        requested: "America/New_York",
        server: "UTC",
      })
    ).toBe("America/New_York");
    expect(
      resolveAnalyticsTimeZone({
        requested: "America/New_York'; drop table activities; --",
      })
    ).toBe("UTC");
  });
});

describe("resolveViewerZone", () => {
  it("uses the browser's zone over a stored one, so a trip never shifts the day", () => {
    expect(
      resolveViewerZone({ browser: "Asia/Tokyo", stored: "America/New_York" })
    ).toBe("Asia/Tokyo");
  });

  it("falls back to the stored zone when the browser sent none or a bad one", () => {
    expect(resolveViewerZone({ browser: null, stored: "Europe/Berlin" })).toBe(
      "Europe/Berlin"
    );
    expect(
      resolveViewerZone({ browser: "Not/AZone", stored: "Europe/Berlin" })
    ).toBe("Europe/Berlin");
  });
});

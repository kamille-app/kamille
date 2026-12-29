import { describe, expect, it } from "vitest";
import {
  activityStats,
  formatActivityDuration,
  statText,
} from "./activity-stats";

function texts(stats: ReturnType<typeof activityStats>) {
  return stats.map((stat) => [stat.label, statText(stat)]);
}

describe("activityStats", () => {
  it("shows distance, time, pace and climb for a run", () => {
    const stats = activityStats(
      {
        sport: "run",
        distanceM: 8200,
        durationSec: 2520,
        elevationGainM: 65,
      },
      "km",
      "m"
    );
    expect(texts(stats)).toEqual([
      ["Distance", "8.2 km"],
      ["Time", "42 min"],
      ["Pace", "5:07 /km"],
      ["Elevation", "65 m"],
    ]);
  });

  it("shows speed for a ride, in the account's units", () => {
    const stats = activityStats(
      {
        sport: "ride",
        distanceM: 24_500,
        durationSec: 3660,
        elevationGainM: 180,
      },
      "mi",
      "ft"
    );
    expect(texts(stats)).toEqual([
      ["Distance", "15.2 mi"],
      ["Time", "1 h 01 m"],
      ["Speed", "15.0 mph"],
      ["Elevation", "591 ft"],
    ]);
  });

  it("leaves out what a lift does not measure", () => {
    const stats = activityStats(
      {
        sport: "strength",
        distanceM: null,
        durationSec: 3840,
        elevationGainM: 0,
      },
      "km",
      "m"
    );
    expect(texts(stats)).toEqual([["Time", "1 h 04 m"]]);
  });

  it("shows no pace without a distance", () => {
    const stats = activityStats(
      { sport: "Run", distanceM: 0, durationSec: 600, elevationGainM: null },
      "km",
      "m"
    );
    expect(texts(stats)).toEqual([["Time", "10 min"]]);
  });
});

describe("formatActivityDuration", () => {
  it("uses minutes under an hour and hours with padded minutes after", () => {
    expect(formatActivityDuration(59 * 60)).toEqual([
      { value: "59", unit: "min" },
    ]);
    expect(formatActivityDuration(11_100)).toEqual([
      { value: "3", unit: "h" },
      { value: "05", unit: "m" },
    ]);
  });
});

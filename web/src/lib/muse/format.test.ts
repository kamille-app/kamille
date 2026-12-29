import { describe, expect, it } from "vitest";
import { formatDistance } from "@/lib/fitness/distance";
import { formatVolume } from "@/lib/fitness/weight";
import {
  clipText,
  formatDurationSec,
  formatMeasurementSummary,
  formatSetDuration,
  formatSetLine,
} from "./format";

describe("muse display formatting", () => {
  it("cuts a text before an emoji, not inside it", () => {
    expect(clipText("abc🍲d", 5)).toBe("abc…");
    expect(clipText("abc🍲", 5)).toBe("abc🍲");
  });

  it("formats duration from seconds", () => {
    expect(formatDurationSec(1800)).toBe("30m");
    expect(formatDurationSec(5400)).toBe("1h 30m");
    expect(formatDurationSec(null)).toBe("-");
  });

  it("formats a set with reps, weight, and a short duration", () => {
    expect(formatSetDuration(75)).toBe("1m 15s");
    expect(formatSetDuration(20)).toBe("20s");
    expect(formatSetDuration(null)).toBeNull();
    expect(
      formatSetLine({
        setNumber: 2,
        reps: 8,
        weight: "135.0 lbs",
        duration: "20s",
        distance: null,
        notes: "paused",
      })
    ).toBe("2. 8 reps 135.0 lbs 20s (paused)");
  });

  it("summarizes the latest measurement and recent check-ins", () => {
    expect(
      formatMeasurementSummary({
        latest: [
          {
            name: "Weight",
            displayValue: "176.4",
            displayUnit: "lbs",
            recordedOn: "2026-10-07",
          },
        ],
        checkIns: [
          {
            recordedOn: "2026-10-07",
            notes: null,
            measurements: [
              {
                name: "Weight",
                displayValue: "176.4",
                displayUnit: "lbs",
              },
            ],
          },
        ],
      })
    ).toBe(
      "Latest:\nWeight 176.4 lbs on 2026-10-07\nRecent check-ins:\n2026-10-07: Weight 176.4 lbs"
    );
    expect(formatMeasurementSummary({ latest: [], checkIns: [] })).toBe(
      "No measurements logged."
    );
  });

  it("uses the account distance and weight units", () => {
    expect(formatDistance(5000, "km")).toBe("5.0 km");
    expect(formatDistance(5000, "mi")).toBe("3.1 mi");
    expect(formatVolume(100, "lbs")).toBe("220.5 lbs");
  });
});

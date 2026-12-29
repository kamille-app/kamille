import { describe, expect, it } from "vitest";
import { formatDistance, formatPace } from "./distance";

describe("formatDistance", () => {
  it("formats meters as kilometers by default", () => {
    expect(formatDistance(27_600)).toBe("27.6 km");
  });

  it("formats meters as miles", () => {
    expect(formatDistance(1609.344, "mi")).toBe("1.0 mi");
    expect(formatDistance(27_600, "mi")).toBe("17.1 mi");
  });

  it("returns a dash for a missing distance", () => {
    expect(formatDistance(null, "mi")).toBe("-");
  });
});

describe("formatPace", () => {
  it("formats minutes per kilometer and per mile", () => {
    expect(formatPace(5000, 1800, "km")).toBe("6:00/km");
    expect(formatPace(5000, 1800, "mi")).toBe("9:39/mi");
  });

  it("returns null when distance or duration is missing", () => {
    expect(formatPace(null, 1800, "km")).toBeNull();
    expect(formatPace(5000, 0, "mi")).toBeNull();
  });
});

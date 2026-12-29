import { describe, expect, it } from "vitest";
import { normalizeAnalyticsView } from "./view";

describe("normalizeAnalyticsView", () => {
  it("keeps the two views", () => {
    expect(normalizeAnalyticsView("strength")).toBe("strength");
    expect(normalizeAnalyticsView("cardio")).toBe("cardio");
  });

  it("maps the old provider names", () => {
    expect(normalizeAnalyticsView("hevy")).toBe("strength");
    expect(normalizeAnalyticsView("strava")).toBe("cardio");
  });

  it("falls back to strength", () => {
    expect(normalizeAnalyticsView(undefined)).toBe("strength");
    expect(normalizeAnalyticsView(null)).toBe("strength");
    expect(normalizeAnalyticsView("whoop")).toBe("strength");
    expect(normalizeAnalyticsView("constructor")).toBe("strength");
  });
});

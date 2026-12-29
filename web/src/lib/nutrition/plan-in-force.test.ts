import { describe, expect, it } from "vitest";
import { planInForce } from "./plan-in-force";

const plans = [
  { id: "first", effectiveFrom: "2026-12-01" },
  { id: "morning", effectiveFrom: "2026-12-23" },
  { id: "evening", effectiveFrom: "2026-12-23" },
];

describe("planInForce", () => {
  it.each([
    ["2026-11-20", "first"],
    ["2026-12-01", "first"],
    ["2026-12-22", "first"],
    ["2026-12-23", "evening"],
    ["2026-12-30", "evening"],
  ])("measures %s against the %s plan", (day, id) => {
    expect(planInForce(plans, day)?.id).toBe(id);
  });

  it("has nothing to say without a plan", () => {
    expect(planInForce([], "2026-12-23")).toBeNull();
  });
});

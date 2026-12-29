import { describe, expect, it } from "vitest";
import { formatWeight } from "@/lib/fitness/weight";
import { nutritionWeightChart, nutritionWeightYDomain } from "./weight-charts";

const samples = [
  { date: "2026-12-01", weightKg: 104.14, trendKg: 103.2 },
  { date: "2026-12-08", weightKg: 80, trendKg: 80.04 },
] as const;

describe("nutritionWeightChart", () => {
  it("plots kilograms at one decimal on one shared date axis", () => {
    const chart = nutritionWeightChart(samples, "kg");

    expect(chart.dates).toEqual(["12/01", "12/08"]);
    expect(chart.scale).toEqual([
      { x: "12/01", y: 104.1 },
      { x: "12/08", y: 80 },
    ]);
    expect(chart.trend).toEqual([
      { x: "12/01", y: 103.2 },
      { x: "12/08", y: 80 },
    ]);
    expect(chart.scale[0]?.y).toBe(
      Number.parseFloat(formatWeight(104.14, "kg", 1))
    );
  });

  it("converts to the account's pounds with the shared weight helper", () => {
    const chart = nutritionWeightChart(samples, "lbs");

    expect(chart.scale).toEqual([
      {
        x: "12/01",
        y: Number.parseFloat(formatWeight(104.14, "lbs", 1)),
      },
      { x: "12/08", y: Number.parseFloat(formatWeight(80, "lbs", 1)) },
    ]);
    expect(chart.trend).toEqual([
      {
        x: "12/01",
        y: Number.parseFloat(formatWeight(103.2, "lbs", 1)),
      },
      { x: "12/08", y: Number.parseFloat(formatWeight(80.04, "lbs", 1)) },
    ]);
    expect(chart.scale[0]?.y).toBe(229.6);
    expect(chart.scale[1]?.y).toBe(176.4);
    expect(chart.scale[0]?.y).not.toBe(samples[0].weightKg);
  });

  it("fits one nice y-domain to both kilogram series", () => {
    const chart = nutritionWeightChart(samples, "kg");

    expect(chart.yDomain).toEqual([80, 105]);
    expect(nutritionWeightYDomain([...chart.scale, ...chart.trend])).toEqual([
      80, 105,
    ]);
  });

  it("fits one nice y-domain to both pound series", () => {
    const chart = nutritionWeightChart(samples, "lbs");

    expect(chart.yDomain).toEqual([170, 230]);
  });

  it("keeps a readable range for a single weigh-in", () => {
    const kg = nutritionWeightChart(
      [{ date: "2026-12-01", weightKg: 104.14, trendKg: 103.2 }],
      "kg"
    );
    const lbs = nutritionWeightChart(
      [{ date: "2026-12-01", weightKg: 104.14, trendKg: 103.2 }],
      "lbs"
    );

    expect(kg.yDomain).toEqual([103.2, 104.2]);
    expect(lbs.yDomain).toEqual([227.5, 230]);
    expect(kg.yDomain?.[0]).toBeLessThan(kg.yDomain?.[1] ?? 0);
    expect(lbs.yDomain?.[0]).toBeLessThan(lbs.yDomain?.[1] ?? 0);
  });

  it("expands an all-equal series so the axis still has ticks", () => {
    const kg = nutritionWeightChart(
      [
        { date: "2026-12-01", weightKg: 100, trendKg: 100 },
        { date: "2026-12-02", weightKg: 100, trendKg: 100 },
      ],
      "kg"
    );
    const lbs = nutritionWeightChart(
      [
        { date: "2026-12-01", weightKg: 100, trendKg: 100 },
        { date: "2026-12-02", weightKg: 100, trendKg: 100 },
      ],
      "lbs"
    );

    expect(kg.yDomain).toEqual([94, 106]);
    expect(lbs.yDomain).toEqual([205, 235]);
    expect(kg.yDomain?.[0]).toBeLessThan(100);
    expect(kg.yDomain?.[1]).toBeGreaterThan(100);
    expect(lbs.yDomain?.[0]).toBeLessThan(
      Number.parseFloat(formatWeight(100, "lbs", 1))
    );
    expect(lbs.yDomain?.[1]).toBeGreaterThan(
      Number.parseFloat(formatWeight(100, "lbs", 1))
    );
  });

  it("returns no domain when there are no weigh-ins", () => {
    expect(nutritionWeightChart([], "kg").yDomain).toBeUndefined();
    expect(nutritionWeightYDomain([])).toBeUndefined();
  });
});

import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import type { StrategyResponse } from "@/components/nutrition/types";
import { NutritionCharts } from "./NutritionCharts";

type Series = {
  label: string;
  rows: ReadonlyArray<{ x: string; y: number }>;
};

function seriesRows(series: Series): string {
  return series.rows.map((row) => `${row.x}:${row.y}`).join("|");
}

vi.mock("@/components/analytics/charts/comparison-chart", () => ({
  AnalyticsComparisonChart: ({
    ariaLabel,
    baseline,
    overlay,
    unit,
    xValues,
    yDecimals,
    yDomain,
  }: {
    ariaLabel: string;
    baseline: Series;
    overlay: Series;
    unit?: string;
    xValues: readonly string[];
    yDecimals?: number;
    yDomain?: readonly [number, number];
  }) => (
    <div
      aria-label={ariaLabel}
      data-baseline={`${baseline.label}=${seriesRows(baseline)}`}
      data-decimals={yDecimals ?? ""}
      data-domain={yDomain ? `${yDomain[0]}:${yDomain[1]}` : ""}
      data-overlay={`${overlay.label}=${seriesRows(overlay)}`}
      data-unit={unit ?? ""}
      data-x={xValues.join("|")}
    />
  ),
}));

function strategy(unit: "kg" | "lbs"): StrategyResponse {
  return {
    profile: null,
    goal: null,
    program: null,
    weightUnit: unit,
    referenceWeightKg: 104.14,
    expenditure: null,
    weights: [{ date: "2026-12-01", weightKg: 104.14, trendKg: 103.2 }],
    checkIn: null,
    nextCheckInOn: null,
    goalProgress: null,
    pastGoals: [],
    history: [],
  };
}

describe("NutritionCharts", () => {
  it("draws scale and trend weight on one chart in pounds at one decimal", async () => {
    render(<NutritionCharts strategy={strategy("lbs")} />);

    const chart = await screen.findByLabelText("Scale and trend weight");
    expect(chart).toHaveAttribute("data-overlay", "Scale weight=12/01:229.6");
    expect(chart).toHaveAttribute("data-baseline", "Trend weight=12/01:227.5");
    expect(chart).toHaveAttribute("data-unit", "lbs");
    expect(chart).toHaveAttribute("data-decimals", "1");
    expect(chart).toHaveAttribute("data-domain", "227.5:230");
    expect(chart).toHaveAttribute("data-x", "12/01");
  });

  it("keeps a kilogram account on kilograms", async () => {
    render(<NutritionCharts strategy={strategy("kg")} />);

    const chart = await screen.findByLabelText("Scale and trend weight");
    expect(chart).toHaveAttribute("data-overlay", "Scale weight=12/01:104.1");
    expect(chart).toHaveAttribute("data-baseline", "Trend weight=12/01:103.2");
    expect(chart).toHaveAttribute("data-unit", "kg");
    expect(chart).toHaveAttribute("data-domain", "103.2:104.2");
  });

  it("draws intake over expenditure on every date and skips unlogged days", async () => {
    render(
      <NutritionCharts
        strategy={{
          ...strategy("kg"),
          expenditure: {
            caloriesKcal: 2800,
            staticPriorKcal: 2700,
            confidence: "updating",
            loggedDaysLast7: 2,
            weighInsLast14: 1,
            points: [
              {
                date: "2026-12-01",
                intakeKcal: null,
                expenditureKcal: 2700,
                trendKg: 103.2,
                included: false,
              },
              {
                date: "2026-12-02",
                intakeKcal: 1600,
                expenditureKcal: 2750,
                trendKg: 103.1,
                included: true,
              },
              {
                date: "2026-12-03",
                intakeKcal: 2900,
                expenditureKcal: 2900,
                trendKg: 103,
                included: true,
              },
            ],
          },
        }}
      />
    );

    const chart = await screen.findByLabelText("Expenditure and daily intake");
    expect(chart).toHaveAttribute("data-x", "12/01|12/02|12/03");
    expect(chart).toHaveAttribute(
      "data-overlay",
      "Intake=12/02:1600|12/03:2900"
    );
    expect(chart).toHaveAttribute(
      "data-baseline",
      "Expenditure=12/01:2700|12/02:2750|12/03:2900"
    );
    expect(chart).toHaveAttribute("data-unit", "kcal");
    expect(chart).toHaveAttribute("data-domain", "1600:3000");
  });
});

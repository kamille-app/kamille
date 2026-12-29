import { describe, expect, it } from "vitest";
import { nutritionKcalChart } from "./kcal-charts";

const points = [
  {
    date: "2026-12-01",
    intakeKcal: 1600,
    expenditureKcal: 2700,
  },
  {
    date: "2026-12-02",
    intakeKcal: null,
    expenditureKcal: 2750,
  },
  {
    date: "2026-12-03",
    intakeKcal: 2900,
    expenditureKcal: 2900,
  },
] as const;

describe("nutritionKcalChart", () => {
  it("leaves days with no intake out of the intake line", () => {
    const chart = nutritionKcalChart(points);

    expect(chart.dates).toEqual(["12/01", "12/02", "12/03"]);
    expect(chart.intake).toEqual([
      { x: "12/01", y: 1600 },
      { x: "12/03", y: 2900 },
    ]);
    expect(chart.expenditure).toEqual([
      { x: "12/01", y: 2700 },
      { x: "12/02", y: 2750 },
      { x: "12/03", y: 2900 },
    ]);
  });

  it("fits one nice y-domain to intake and expenditure together", () => {
    const chart = nutritionKcalChart(points);

    expect(chart.yDomain).toEqual([1600, 3000]);
  });

  it("keeps a readable range for a single day", () => {
    const chart = nutritionKcalChart([
      { date: "2026-12-01", intakeKcal: 2100, expenditureKcal: 2700 },
    ]);

    expect(chart.yDomain).toEqual([2100, 2700]);
    expect(chart.yDomain?.[0]).toBeLessThan(chart.yDomain?.[1] ?? 0);
  });

  it("expands an all-equal series so the axis still has ticks", () => {
    const chart = nutritionKcalChart([
      { date: "2026-12-01", intakeKcal: 2700, expenditureKcal: 2700 },
      { date: "2026-12-02", intakeKcal: 2700, expenditureKcal: 2700 },
    ]);

    expect(chart.yDomain).toEqual([2550, 2850]);
    expect(chart.yDomain?.[0]).toBeLessThan(2700);
    expect(chart.yDomain?.[1]).toBeGreaterThan(2700);
  });

  it("returns no domain when there are no points", () => {
    expect(nutritionKcalChart([]).yDomain).toBeUndefined();
  });
});

import { describe, expect, it } from "vitest";
import {
  dailyWeights,
  trendOn,
  trendWeightSeries,
  weightRank,
} from "@/lib/nutrition/trend-weight";

describe("trend weight", () => {
  const date = "2026-03-02";
  const noon = new Date(`${date}T12:00:00Z`);
  const logged = (weightKg: number, time: string) => ({
    date,
    weightKg,
    ...weightRank({
      origin: "kamille",
      providerSlug: null,
      recordedAt: noon,
      createdAt: new Date(`${date}T${time}Z`),
    }),
  });
  const whoop = (weightKg: number, time: string) => ({
    date,
    weightKg,
    ...weightRank({
      origin: "whoop",
      providerSlug: "whoop",
      recordedAt: new Date(`${date}T${time}Z`),
      // Synced after the person's own.
      createdAt: new Date("2026-03-09T00:00:00Z"),
    }),
  });

  it("takes a corrected weight and not the mistake", () => {
    const [mistake, fixed] = [
      logged(90.2, "08:00:00"),
      logged(80.2, "08:01:00"),
    ];
    const day = [{ date, weightKg: 80.2 }];
    expect(dailyWeights([mistake, fixed])).toEqual(day);
    expect(dailyWeights([fixed, mistake])).toEqual(day);
    expect(trendWeightSeries([mistake, fixed])[0]?.trendKg).toBe(80.2);
  });

  it("takes the person's own weight before one from Whoop", () => {
    const [own, copied] = [logged(80, "08:00:00"), whoop(85, "10:00:00")];
    expect(dailyWeights([own, copied])).toEqual([{ date, weightKg: 80 }]);
    expect(dailyWeights([copied, own])).toEqual([{ date, weightKg: 80 }]);
    expect(
      dailyWeights([whoop(84, "11:00:00"), whoop(85, "10:00:00")])
    ).toEqual([{ date, weightKg: 84 }]);
  });

  it("lists the days oldest first, without impossible weights", () => {
    expect(
      dailyWeights([
        { date: "2026-03-02", weightKg: 80 },
        { date: "2026-03-01", weightKg: 79 },
        { date: "2026-03-03", weightKg: 0 },
      ])
    ).toEqual([
      { date: "2026-03-01", weightKg: 79 },
      { date: "2026-03-02", weightKg: 80 },
    ]);
  });

  it("moves only partway toward a weigh-in one day later", () => {
    const series = trendWeightSeries(
      [
        { date: "2026-03-01", weightKg: 80 },
        { date: "2026-03-02", weightKg: 70 },
      ],
      10
    );
    const alpha = 1 - Math.exp(-0.1);
    expect(series[1]?.trendKg).toBeCloseTo(alpha * 70 + (1 - alpha) * 80, 6);
    expect(series[1]?.trendKg).toBeGreaterThan(78);
  });

  it("lets a longer gap move the trend further without jumping all the way", () => {
    const series = trendWeightSeries(
      [
        { date: "2026-03-01", weightKg: 80 },
        { date: "2026-03-11", weightKg: 70 },
      ],
      10
    );
    const alpha = 1 - Math.exp(-1);
    expect(series[1]?.trendKg).toBeCloseTo(alpha * 70 + (1 - alpha) * 80, 6);
    expect(series[1]?.trendKg).toBeGreaterThan(70);
    expect(series[1]?.trendKg).toBeLessThan(80);
  });

  it("looks up a late date without rereading years of earlier weights", () => {
    let datesRead = 0;
    const series = Array.from({ length: 4096 }, (_, i) => {
      const date = new Date(Date.UTC(2010, 0, i + 1))
        .toISOString()
        .slice(0, 10);
      return {
        get date() {
          datesRead++;
          return date;
        },
        weightKg: 80,
        trendKg: 80 + i / 1000,
      };
    });
    expect(trendOn([], "2026-01-01")).toBeNull();
    expect(trendOn(series, "2026-01-01")).toBe(series.at(-1)!.trendKg);
    expect(datesRead).toBeLessThanOrEqual(13);
  });

  it("holds the last trend across days without a weigh-in", () => {
    const series = trendWeightSeries([
      { date: "2026-03-01", weightKg: 80 },
      { date: "2026-03-04", weightKg: 81 },
    ]);
    expect(trendOn(series, "2026-02-28")).toBeNull();
    expect(trendOn(series, "2026-03-01")).toBe(80);
    expect(trendOn(series, "2026-03-03")).toBe(80);
    expect(trendOn(series, "2026-03-04")).toBeCloseTo(
      series[1]?.trendKg ?? 0,
      6
    );
  });
});

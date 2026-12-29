import { describe, expect, it } from "vitest";
import { formatWhoopDayLine, formatWhoopDayList } from "./format";
import {
  presentSleepNeeded,
  presentWhoopDay,
  presentWhoopDayDetail,
  whoopAverages,
  whoopCaloriesKcal,
  whoopTimeAsleepMinutes,
  type WhoopCycleNumbers,
} from "./whoop";

const IN_BED = 30_272_735;
const AWAKE = 1_403_507;

function cycle(overrides: Partial<WhoopCycleNumbers> = {}): WhoopCycleNumbers {
  return {
    localDate: "2026-12-11",
    startTime: "2026-12-11T12:00:00.000Z",
    endTime: "2026-12-12T12:00:00.000Z",
    timezoneOffset: "-05:00",
    strainState: "SCORED",
    strain: 12.4,
    kilojoule: 8288.297,
    avgHr: 72,
    maxHr: 161,
    stepCount: 10_240,
    sleepState: "SCORED",
    sleepStart: "2026-12-11T04:00:00.000Z",
    sleepEnd: "2026-12-11T12:00:00.000Z",
    performance: 86,
    consistency: 80,
    efficiency: 91.695,
    respiratoryRate: 15.2,
    inBedMilli: IN_BED,
    awakeMilli: AWAKE,
    lightMilli: 14_400_000,
    slowWaveMilli: 5_400_000,
    remMilli: 4_800_000,
    noDataMilli: 0,
    disturbanceCount: 12,
    sleepCycleCount: 4,
    sleepNeeded: {
      baseline_milli: 27_000_000,
      need_from_sleep_debt_milli: 360_000,
      need_from_recent_strain_milli: 180_000,
      need_from_recent_nap_milli: -60_000,
    },
    recoveryState: "SCORED",
    recoveryScore: 78,
    restingHr: 48,
    hrvRmssd: 52.04,
    spo2: 96.54,
    skinTempC: 33.7,
    userCalibrating: false,
    naps: [
      {
        id: "secret-nap",
        start: "2026-12-11T18:00:00.000Z",
        end: "2026-12-11T18:30:00.000Z",
        scoreState: "SCORED",
        performance: 40,
      },
    ],
    workouts: [
      {
        id: "secret-workout",
        sportName: "running",
        start: "2026-12-11T15:00:00.000Z",
        end: "2026-12-11T16:00:00.000Z",
        scoreState: "SCORED",
        strain: 8.2,
        averageHeartRate: 140,
        maxHeartRate: 170,
        kilojoule: 2092,
        distanceMeter: 5000,
      },
    ],
    ...overrides,
  };
}

describe("Whoop calories and sleep", () => {
  it("converts kilojoules to estimated kilocalories", () => {
    expect(whoopCaloriesKcal(4184)).toBe(1000);
    expect(whoopCaloriesKcal(8288.297)).toBe(1981);
    expect(whoopCaloriesKcal(null)).toBeNull();
  });

  it("counts time asleep as in bed minus awake", () => {
    expect(whoopTimeAsleepMinutes(IN_BED, AWAKE)).toBe(481);
    expect(whoopTimeAsleepMinutes(IN_BED, null)).toBeNull();
    expect(whoopTimeAsleepMinutes(1_000, 2_000)).toBe(0);
  });

  it("puts estimated calories on the day and skips nulls in averages", () => {
    const scored = presentWhoopDay(cycle());
    const empty = presentWhoopDay(
      cycle({
        localDate: "2026-12-12",
        kilojoule: null,
        strain: null,
        recoveryScore: null,
        recoveryState: "PENDING_SCORE",
        hrvRmssd: null,
        restingHr: null,
        stepCount: null,
        inBedMilli: null,
        awakeMilli: null,
        sleepStart: null,
        sleepEnd: null,
        performance: null,
        efficiency: null,
        consistency: null,
        naps: [],
        workouts: [],
      })
    );

    expect(scored.caloriesBurnedKcal).toBe(1981);
    expect(scored.energyKj).toBe(8288.297);
    expect(scored.timeAsleepMin).toBe(481);
    expect(scored.timeInBedMin).toBe(505);
    expect(empty.caloriesBurnedKcal).toBeNull();
    expect(empty.timeAsleepMin).toBeNull();
    expect(empty.recoveryScore).toBeNull();

    const averages = whoopAverages([scored, empty]);
    expect(averages).toEqual({
      recoveryScore: 78,
      hrvMs: 52,
      restingHr: 48,
      strain: 12.4,
      timeAsleepMin: 481,
      steps: 10_240,
      caloriesBurnedKcal: 1981,
    });
    expect(formatWhoopDayLine(scored)).toContain(
      "estimated calories burned 1981 kcal"
    );
    expect(formatWhoopDayLine(empty)).toContain("recovery pending score");
    expect(
      formatWhoopDayList({
        connected: true,
        lastSyncedAt: null,
        days: [scored, empty],
        averages,
      })
    ).toContain("estimated calories burned 1981 kcal");
  });

  it("reads sleep needed, naps, and workout calories without ids", () => {
    const detail = presentWhoopDayDetail(cycle());
    expect(detail.sleepNeeded).toEqual({
      baselineMin: 450,
      sleepDebtMin: 6,
      recentStrainMin: 3,
      recentNapMin: -1,
    });
    expect(detail.naps).toEqual([
      {
        start: "2026-12-11T18:00:00.000Z",
        end: "2026-12-11T18:30:00.000Z",
        performance: 40,
        state: "SCORED",
      },
    ]);
    expect(detail.workouts[0]).toMatchObject({
      sport: "running",
      caloriesBurnedKcal: 500,
      energyKj: 2092,
      distanceM: 5000,
      avgHr: 140,
      maxHr: 170,
    });
    expect(presentSleepNeeded(null)).toBeNull();
    const encoded = JSON.stringify(detail);
    expect(encoded).not.toContain("secret-nap");
    expect(encoded).not.toContain("secret-workout");
  });
});

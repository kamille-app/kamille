import { describe, expect, it } from "vitest";
import {
  estimatedOneRepMaxKg,
  exerciseDetail,
  hevyOneRepMaxPercent,
  recordsForSets,
  setVolumeKg,
  summarizeExercises,
  type LoggedExerciseSet,
} from "./exercise-records";

function loggedSet(
  overrides: Partial<LoggedExerciseSet> &
    Pick<LoggedExerciseSet, "activityId" | "exerciseName">
): LoggedExerciseSet {
  return {
    weightKg: null,
    reps: null,
    activityTitle: null,
    performedAt: "2026-01-01T00:00:00.000Z",
    ...overrides,
  };
}

describe("Hevy estimated one-rep max", () => {
  it("uses the published percentage for ten reps", () => {
    expect(hevyOneRepMaxPercent(10)).toBe(75);
    expect(estimatedOneRepMaxKg(75, 10)).toBe(100);
  });

  it("keeps one-rep sets equal to the weight lifted", () => {
    expect(hevyOneRepMaxPercent(1)).toBe(100);
    expect(estimatedOneRepMaxKg(80, 1)).toBe(80);
  });

  it("holds the estimate at 50 percent after 30 reps", () => {
    expect(hevyOneRepMaxPercent(30)).toBe(50);
    expect(hevyOneRepMaxPercent(35)).toBe(50);
    expect(estimatedOneRepMaxKg(20, 30)).toBe(40);
    expect(estimatedOneRepMaxKg(20, 35)).toBe(40);
  });

  it("skips sets that cannot produce an estimate", () => {
    expect(estimatedOneRepMaxKg(0, 10)).toBeNull();
    expect(estimatedOneRepMaxKg(75, 0)).toBeNull();
    expect(hevyOneRepMaxPercent(0.4)).toBeNull();
  });
});

describe("exercise records", () => {
  it("picks the heaviest weight and the best set volume", () => {
    const records = recordsForSets([
      {
        weightKg: 60,
        reps: 8,
        activityId: "light",
        performedAt: "2026-01-01T00:00:00.000Z",
      },
      {
        weightKg: "100.00",
        reps: 3,
        activityId: "heavy",
        performedAt: "2026-02-01T00:00:00.000Z",
      },
      {
        weightKg: 80,
        reps: 10,
        activityId: "volume",
        performedAt: "2026-03-01T00:00:00.000Z",
      },
    ]);

    expect(records.heaviestWeight).toMatchObject({
      valueKg: 100,
      weightKg: 100,
      reps: 3,
      activityId: "heavy",
    });
    expect(records.bestSetVolume).toMatchObject({
      valueKg: 800,
      weightKg: 80,
      reps: 10,
      activityId: "volume",
    });
    // 80 kg × 10 (75%) estimates higher than 100 kg × 3 (94%).
    expect(records.estimatedOneRepMax).toMatchObject({
      weightKg: 80,
      reps: 10,
      activityId: "volume",
    });
    expect(records.estimatedOneRepMax?.valueKg).toBeCloseTo((80 * 100) / 75);
  });

  it("skips empty and zero sets", () => {
    const records = recordsForSets([
      {
        weightKg: null,
        reps: 10,
        activityId: "missing-weight",
        performedAt: "2026-04-01T00:00:00.000Z",
      },
      {
        weightKg: 40,
        reps: null,
        activityId: "missing-reps",
        performedAt: "2026-04-02T00:00:00.000Z",
      },
      {
        weightKg: 0,
        reps: 10,
        activityId: "zero-weight",
        performedAt: "2026-04-03T00:00:00.000Z",
      },
      {
        weightKg: 50,
        reps: 0,
        activityId: "zero-reps",
        performedAt: "2026-04-04T00:00:00.000Z",
      },
    ]);

    expect(setVolumeKg(null, 10)).toBeNull();
    expect(setVolumeKg(40, null)).toBeNull();
    expect(setVolumeKg(0, 10)).toBeNull();
    expect(setVolumeKg(50, 0)).toBeNull();
    expect(records.estimatedOneRepMax).toBeNull();
    expect(records.bestSetVolume).toBeNull();
    expect(records.heaviestWeight).toMatchObject({
      valueKg: 50,
      reps: 0,
      activityId: "zero-reps",
    });
  });

  it("keeps the later set when a record ties", () => {
    const records = recordsForSets([
      {
        weightKg: 75,
        reps: 10,
        activityId: "earlier",
        performedAt: "2026-01-01T00:00:00.000Z",
      },
      {
        weightKg: 100,
        reps: 1,
        activityId: "later",
        performedAt: "2026-06-01T00:00:00.000Z",
      },
    ]);

    expect(records.estimatedOneRepMax).toMatchObject({
      valueKg: 100,
      activityId: "later",
      performedAt: "2026-06-01T00:00:00.000Z",
    });
    expect(records.heaviestWeight?.activityId).toBe("later");
    expect(records.bestSetVolume).toMatchObject({
      valueKg: 750,
      activityId: "earlier",
    });
  });
});

describe("exercise summaries", () => {
  it("sums session volume and keeps the last 12 sessions", () => {
    const sets: LoggedExerciseSet[] = [];
    for (let index = 0; index < 13; index += 1) {
      const day = String(index + 1).padStart(2, "0");
      sets.push(
        loggedSet({
          exerciseName: "Bench Press (Barbell)",
          activityId: `workout-${index}`,
          activityTitle: `Session ${index}`,
          performedAt: `2026-01-${day}T12:00:00.000Z`,
          weightKg: 20,
          reps: 5,
        }),
        loggedSet({
          exerciseName: "Bench Press (Barbell)",
          activityId: `workout-${index}`,
          performedAt: `2026-01-${day}T12:00:00.000Z`,
          weightKg: 20,
          reps: 5,
        })
      );
    }
    sets.push(
      loggedSet({
        exerciseName: "Squat (Barbell)",
        activityId: "squat",
        performedAt: "2026-02-01T12:00:00.000Z",
        weightKg: 100,
        reps: 5,
      })
    );

    const summaries = summarizeExercises(sets, "bench");
    expect(summaries).toHaveLength(1);
    expect(summaries[0]?.name).toBe("Bench Press (Barbell)");
    expect(summaries[0]?.recentVolumes).toHaveLength(12);
    expect(summaries[0]?.recentVolumes[0]?.volumeKg).toBe(200);
    expect(summaries[0]?.recentVolumes[0]?.performedAt).toBe(
      "2026-01-02T12:00:00.000Z"
    );
    expect(summaries[0]?.lastPerformedAt).toBe("2026-01-13T12:00:00.000Z");

    const detail = exerciseDetail(sets, "Bench Press (Barbell)");
    expect(detail?.volumeSeries).toHaveLength(13);
    expect(detail?.volumeSeries[0]?.volumeKg).toBe(200);
    expect(detail?.volumeSeries[0]?.heaviestWeightKg).toBe(20);
    expect(detail?.volumeSeries[0]?.estimatedOneRepMaxKg).toBeCloseTo(
      (20 * 100) / 89
    );
    expect(detail?.workouts[0]?.id).toBe("workout-12");
    expect(detail?.workouts[0]?.setCount).toBe(2);
    expect(exerciseDetail(sets, "Missing")).toBeNull();
  });

  it("keeps each session's best 1RM and heaviest weight", () => {
    const detail = exerciseDetail(
      [
        loggedSet({
          exerciseName: "Bench Press (Barbell)",
          activityId: "builder",
          performedAt: "2026-01-01T12:00:00.000Z",
          weightKg: 60,
          reps: 8,
        }),
        loggedSet({
          exerciseName: "Bench Press (Barbell)",
          activityId: "builder",
          performedAt: "2026-01-01T12:00:00.000Z",
          weightKg: 70,
          reps: 5,
        }),
        loggedSet({
          exerciseName: "Bench Press (Barbell)",
          activityId: "peak",
          performedAt: "2026-02-01T12:00:00.000Z",
          weightKg: 80,
          reps: 10,
        }),
        loggedSet({
          exerciseName: "Bench Press (Barbell)",
          activityId: "bodyweight",
          performedAt: "2026-03-01T12:00:00.000Z",
          weightKg: null,
          reps: 8,
        }),
      ],
      "Bench Press (Barbell)"
    );

    expect(detail?.volumeSeries[0]).toMatchObject({
      volumeKg: 60 * 8 + 70 * 5,
      heaviestWeightKg: 70,
    });
    expect(detail?.volumeSeries[0]?.estimatedOneRepMaxKg).toBeCloseTo(
      (70 * 100) / 89
    );
    expect(detail?.volumeSeries[1]).toMatchObject({
      volumeKg: 800,
      heaviestWeightKg: 80,
    });
    expect(detail?.volumeSeries[1]?.estimatedOneRepMaxKg).toBeCloseTo(
      (80 * 100) / 75
    );
    expect(detail?.volumeSeries[2]).toMatchObject({
      volumeKg: 0,
      heaviestWeightKg: null,
      estimatedOneRepMaxKg: null,
    });
  });

  it("leaves warm-up sets out of records, volume and set counts", () => {
    const sets = [
      loggedSet({
        exerciseName: "Bench Press (Barbell)",
        activityId: "workout",
        weightKg: 100,
        reps: 10,
        setType: "warmup",
      }),
      loggedSet({
        exerciseName: "Bench Press (Barbell)",
        activityId: "workout",
        weightKg: 40,
        reps: 5,
        setType: "normal",
      }),
    ];
    expect(recordsForSets(sets).heaviestWeight?.weightKg).toBe(40);
    expect(recordsForSets(sets).estimatedOneRepMax?.weightKg).toBe(40);
    const detail = exerciseDetail(sets, "Bench Press (Barbell)");
    expect(detail?.workouts[0]).toMatchObject({ volumeKg: 200, setCount: 1 });
    expect(summarizeExercises(sets)[0]?.recentVolumes[0]?.volumeKg).toBe(200);
  });

  it("keeps a warm-up-only exercise in the list and on its page", () => {
    const sets = [
      loggedSet({
        exerciseName: "Face Pull",
        activityId: "workout",
        activityTitle: "Shoulders",
        weightKg: 20,
        reps: 15,
        setType: "warmup",
      }),
    ];
    const summary = summarizeExercises(sets);
    expect(summary).toHaveLength(1);
    expect(summary[0]).toMatchObject({
      name: "Face Pull",
      estimatedOneRepMaxKg: null,
      heaviestWeightKg: null,
      bestSetVolumeKg: null,
    });
    const detail = exerciseDetail(sets, "Face Pull");
    expect(detail).toMatchObject({
      name: "Face Pull",
      estimatedOneRepMax: null,
      heaviestWeight: null,
      bestSetVolume: null,
    });
    expect(detail?.workouts).toEqual([
      expect.objectContaining({
        title: "Shoulders",
        volumeKg: 0,
        setCount: 0,
      }),
    ]);
  });
});

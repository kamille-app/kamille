import { describe, expect, it } from "vitest";
import {
  displayCarryDistance,
  displayWeightFromKg,
  kgStringForEnteredWeight,
  metersForCarryDistance,
} from "./display-units";
import {
  buildLogRequest,
  draftFromWorkout,
  freshDraft,
} from "./log-workout-draft";
import {
  storedHevySetType,
  displayedSetNumber,
  isWorkingSet,
} from "./set-kind";
import { computeVolumeKg } from "./volume";
import {
  instantFieldsInZone,
  isFutureInstant,
  zonedWallTimeToUtc,
} from "./workout-clock";

describe("workout units", () => {
  it("stores 22.5 lbs and reads it back as 22.5", () => {
    const stored = kgStringForEnteredWeight("22.5", "lbs");
    expect(stored).toBe("10.21");
    expect(displayWeightFromKg(stored!, "lbs")).toBe("22.5");
    expect(displayWeightFromKg("10.21", "kg")).toBe("10.21");
  });

  it("sends the stored kilograms when the displayed weight is unchanged", () => {
    const draft = freshDraft({ date: "2026-06-10", time: "15:00" });
    draft.title = "Arms";
    draft.durationMin = "30";
    draft.exercises = [
      {
        key: "ex",
        exerciseId: "11111111-1111-4111-8111-111111111111",
        name: "Curl",
        trackingType: "weight_reps",
        sets: [
          {
            key: "set",
            setType: null,
            weight: "22.5",
            reps: "10",
            duration: "",
            distance: "",
            originalWeight: "22.5",
            originalWeightKg: "10.21",
            originalDistance: null,
            originalDistanceM: null,
          },
        ],
      },
    ];
    const built = buildLogRequest(
      draft,
      { weight: "lbs", distance: "mi" },
      "UTC",
      "22222222-2222-4222-8222-222222222222"
    );
    expect("body" in built).toBe(true);
    if (!("body" in built)) {
      return;
    }
    const exercises = built.body.exercises as Array<{
      sets: Array<{ weightKg: string }>;
    }>;
    expect(exercises[0]?.sets[0]?.weightKg).toBe("10.21");
  });
});

describe("workout clock", () => {
  it("stores a New York winter morning as the UTC clock", () => {
    const zoned = zonedWallTimeToUtc("2026-12-11", "07:32", "America/New_York");
    expect(zoned.ok).toBe(true);
    if (!zoned.ok) {
      return;
    }
    expect(zoned.instant.toISOString()).toBe("2026-12-11T12:32:00.000Z");
  });

  it("stores a New York summer morning an hour earlier in UTC", () => {
    const zoned = zonedWallTimeToUtc("2026-07-11", "07:32", "America/New_York");
    expect(zoned.ok).toBe(true);
    if (!zoned.ok) {
      return;
    }
    expect(zoned.instant.toISOString()).toBe("2026-07-11T11:32:00.000Z");
  });

  it("rejects the hour clocks skip in the spring", () => {
    const zoned = zonedWallTimeToUtc("2026-03-08", "02:30", "America/New_York");
    expect(zoned).toEqual({ ok: false, reason: "gap" });
  });

  it("picks the first occurrence when clocks fall back", () => {
    const zoned = zonedWallTimeToUtc("2026-11-01", "01:30", "America/New_York");
    expect(zoned.ok).toBe(true);
    if (!zoned.ok) {
      return;
    }
    expect(zoned.instant.toISOString()).toBe("2026-11-01T05:30:00.000Z");
    expect(instantFieldsInZone(zoned.instant, "America/New_York")).toEqual({
      date: "2026-11-01",
      time: "01:30",
    });
  });

  it.each([
    // East of UTC, and where the zone or the change is a half hour.
    ["2026-10-25", "02:30", "Europe/Berlin", "2026-10-25T00:30:00.000Z"],
    ["2026-04-05", "02:30", "Australia/Adelaide", "2026-04-04T16:00:00.000Z"],
    ["2026-04-05", "01:45", "Australia/Lord_Howe", "2026-04-04T14:45:00.000Z"],
    // The hours beside a change happen once.
    ["2026-10-25", "01:59", "Europe/Berlin", "2026-10-24T23:59:00.000Z"],
    ["2026-10-25", "03:00", "Europe/Berlin", "2026-10-25T02:00:00.000Z"],
    ["2026-03-29", "01:59", "Europe/Berlin", "2026-03-29T00:59:00.000Z"],
    ["2026-03-29", "03:00", "Europe/Berlin", "2026-03-29T01:00:00.000Z"],
  ])("%s %s in %s is the first there is", (date, time, zone, expected) => {
    const zoned = zonedWallTimeToUtc(date, time, zone);
    expect(zoned.ok && zoned.instant.toISOString()).toBe(expected);
  });

  it("rejects a start in the future and allows one that just began", () => {
    const now = new Date("2026-06-10T15:00:30.000Z");
    expect(isFutureInstant(new Date("2026-06-10T15:02:00.000Z"), now)).toBe(
      true
    );
    expect(isFutureInstant(new Date("2026-06-10T15:00:00.000Z"), now)).toBe(
      false
    );
  });
});

describe("editing a logged workout", () => {
  it("keeps the original instant when the date and time were not touched", () => {
    const draft = draftFromWorkout(
      {
        sport: "strength",
        title: null,
        notes: null,
        durationSec: null,
        distanceM: null,
        avgHr: null,
        visibility: "followers",
        startTimeUtc: "2026-11-01T06:30:45Z",
        sets: [],
      },
      { weight: "lbs", distance: "mi" },
      { date: "2026-11-01", time: "01:30" },
      "America/New_York"
    );
    expect(draft.title).toBe("Strength workout");
    expect(draft.allowEmptySets).toBe(true);
    const built = buildLogRequest(
      draft,
      { weight: "lbs", distance: "mi" },
      "America/New_York",
      "33333333-3333-4333-8333-333333333333"
    );
    expect(built).toMatchObject({
      body: {
        preservedStart: "2026-11-01T06:30:45Z",
        durationSec: null,
        exercises: [],
      },
    });
  });

  it("drops the original instant after the start time changes", () => {
    const draft = draftFromWorkout(
      {
        sport: "strength",
        title: "Push",
        notes: null,
        durationSec: 600,
        distanceM: null,
        avgHr: null,
        visibility: "followers",
        startTimeUtc: "2026-06-10T15:00:40Z",
        sets: [],
      },
      { weight: "kg", distance: "km" },
      { date: "2026-06-10", time: "15:00" },
      "UTC"
    );
    draft.startTime = "15:05";
    const built = buildLogRequest(
      draft,
      { weight: "kg", distance: "km" },
      "UTC",
      "33333333-3333-4333-8333-333333333333"
    );
    expect(built).toMatchObject({ body: { preservedStart: null } });
  });

  it("stores a farmer's carry in metres and reads yards back", () => {
    expect(metersForCarryDistance("20", "km")).toBe(20);
    expect(displayCarryDistance(20, "km")).toBe("20");
    const yards = metersForCarryDistance("22", "mi");
    expect(yards).toBe(20);
    expect(displayCarryDistance(yards!, "mi")).toBe("22");
  });
});

describe("set kind", () => {
  it("treats null as a working set and ignores only warm-ups", () => {
    expect(isWorkingSet(null)).toBe(true);
    expect(isWorkingSet("dropset")).toBe(true);
    expect(isWorkingSet("warmup")).toBe(false);
    expect(storedHevySetType("Warmup")).toBe("warmup");
    expect(storedHevySetType("failure")).toBe("failure");
    expect(storedHevySetType("mystery")).toBeNull();
    expect(storedHevySetType("")).toBeNull();
    const sets = [
      { setType: "warmup" },
      { setType: null },
      { setType: "dropset" },
    ];
    expect(sets.map((_, index) => displayedSetNumber(sets, index))).toEqual([
      "W",
      "1",
      "2",
    ]);
    expect(
      computeVolumeKg([
        { weightKg: "100", reps: 10, setType: "warmup" },
        { weightKg: "40", reps: 5, setType: null },
      ])
    ).toBe(200);
  });
});

import { describe, expect, it } from "vitest";
import {
  displayWeightFromKg,
  kgStringForEnteredWeight,
  metersForCarryDistance,
  metersForEnteredDistance,
} from "@/lib/fitness/display-units";
import { readRoutineWrite } from "@/lib/fitness/routine-body";
import {
  buildRoutineRequest,
  draftFromRoutine,
  parseRepTarget,
  type RoutineDraft,
} from "@/lib/fitness/routine-draft";

const exerciseId = "11111111-1111-4111-8111-111111111111";

describe("typed weights and distances", () => {
  it("take a decimal comma, and nothing that is unclear", () => {
    expect(kgStringForEnteredWeight("22,5", "kg")).toBe("22.50");
    expect(metersForEnteredDistance("5,2", "km")).toBe(5200);
    expect(metersForCarryDistance("40,4", "km")).toBe(40);
    for (const text of ["1,500", "20 kg", "-5", "1e3"]) {
      expect(kgStringForEnteredWeight(text, "kg"), text).toBeNull();
      expect(metersForEnteredDistance(text, "km"), text).toBeNull();
      expect(metersForCarryDistance(text, "km"), text).toBeNull();
    }
  });

  it("take back every weight as it is shown, with three decimals too", () => {
    expect(kgStringForEnteredWeight("22.505", "lbs")).not.toBeNull();
    for (let cents = 1; cents < 30_000; cents += 7) {
      const kg = (cents / 100).toFixed(2);
      expect(
        kgStringForEnteredWeight(displayWeightFromKg(kg, "lbs"), "lbs")
      ).toBe(kg);
    }
  });
});

describe("routine drafts", () => {
  it("reads a single rep target or a range", () => {
    expect(parseRepTarget("")).toEqual({
      ok: true,
      reps: null,
      repRangeStart: null,
      repRangeEnd: null,
    });
    expect(parseRepTarget("8")).toMatchObject({ ok: true, reps: 8 });
    expect(parseRepTarget("8–12")).toEqual({
      ok: true,
      reps: null,
      repRangeStart: 8,
      repRangeEnd: 12,
    });
    expect(parseRepTarget("8—12")).toMatchObject({
      ok: true,
      repRangeStart: 8,
      repRangeEnd: 12,
    });
    expect(parseRepTarget("8 12")).toMatchObject({
      ok: true,
      repRangeStart: 8,
      repRangeEnd: 12,
    });
    expect(parseRepTarget("12-8").ok).toBe(false);
  });

  it("keeps an untouched pound value as the stored kilograms", () => {
    const kg = kgStringForEnteredWeight("22.5", "lbs");
    expect(kg).toBeTruthy();
    const draft: RoutineDraft = {
      name: "Arms",
      notes: "",
      exercises: [
        {
          key: "exercise",
          exerciseId,
          name: "Curl",
          trackingType: "weight_reps",
          rest: "90",
          notes: "",
          supersetId: null,
          sets: [
            {
              key: "set",
              setType: null,
              weight: "22.5",
              reps: "8–12",
              duration: "",
              distance: "",
              originalWeight: "22.5",
              originalWeightKg: kg,
              originalDistance: null,
              originalDistanceM: null,
            },
          ],
        },
      ],
    };
    const built = buildRoutineRequest(draft, { weight: "lbs", distance: "mi" });
    expect("body" in built).toBe(true);
    if (!("body" in built)) {
      return;
    }
    expect(built.body.exercises[0]?.sets[0]).toMatchObject({
      weightKg: kg,
      reps: null,
      repRangeStart: 8,
      repRangeEnd: 12,
    });
    expect(built.body.exercises[0]?.restSeconds).toBe(90);

    const again = draftFromRoutine(
      {
        name: "Arms",
        notes: null,
        exercises: [
          {
            exerciseId,
            name: "Curl",
            trackingType: "weight_reps",
            restSeconds: 90,
            notes: null,
            supersetId: null,
            sets: [
              {
                setType: null,
                reps: null,
                repRangeStart: 8,
                repRangeEnd: 12,
                weightKg: kg,
                durationSec: null,
                distanceM: null,
              },
            ],
          },
        ],
      },
      { weight: "lbs", distance: "mi" }
    );
    expect(again.exercises[0]?.sets[0]?.weight).toBe("22.5");
    const roundTrip = buildRoutineRequest(again, {
      weight: "lbs",
      distance: "mi",
    });
    if (!("body" in roundTrip)) {
      throw new Error("round trip failed");
    }
    expect(roundTrip.body.exercises[0]?.sets[0]?.weightKg).toBe(kg);
  });

  it("allows empty targets and rejects a name that is too long", () => {
    const empty = buildRoutineRequest(
      {
        name: "Empty targets",
        notes: "",
        exercises: [
          {
            key: "exercise",
            exerciseId,
            name: "Plank",
            trackingType: "duration",
            rest: "",
            notes: "",
            supersetId: null,
            sets: [
              {
                key: "set",
                setType: "warmup",
                weight: "",
                reps: "",
                duration: "",
                distance: "",
                originalWeight: null,
                originalWeightKg: null,
                originalDistance: null,
                originalDistanceM: null,
              },
            ],
          },
        ],
      },
      { weight: "kg", distance: "km" }
    );
    expect("body" in empty).toBe(true);

    const limited = readRoutineWrite(
      {
        name: "a".repeat(201),
        notes: null,
        exercises: [],
      },
      false
    );
    expect("fields" in limited && limited.fields.name).toBeTruthy();
  });
});

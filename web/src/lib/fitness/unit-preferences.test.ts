import { describe, expect, it } from "vitest";
import { parse, ValidationError } from "@/lib/validation";
import { updateFitnessPreferencesSchema } from "@/lib/validation/fitness-preferences";
import {
  FITNESS_UNITS_STORAGE_KEY,
  fitnessPreferenceColumns,
  fitnessPreferenceResponse,
  hydrateFitnessPreferences,
  readLocalFitnessUnits,
  summaryUnitsFromColumns,
  writeLocalFitnessUnits,
  type UnitPreferenceStorage,
} from "@/lib/fitness/unit-preferences";

class MemoryStorage implements UnitPreferenceStorage {
  private readonly values = new Map<string, string>();

  getItem(key: string): string | null {
    return this.values.get(key) ?? null;
  }

  setItem(key: string, value: string): void {
    this.values.set(key, value);
  }
}

const unsetSaved = {
  fitnessWeightUnit: false,
  fitnessDistanceUnit: false,
  fitnessElevationUnit: false,
};

describe("fitness preference validation", () => {
  it("accepts a partial unit patch and drops unknown keys", () => {
    expect(
      parse(updateFitnessPreferencesSchema, {
        fitnessWeightUnit: "lbs",
        fitnessDistanceUnit: "mi",
        extra: true,
      })
    ).toEqual({
      fitnessWeightUnit: "lbs",
      fitnessDistanceUnit: "mi",
    });
    expect(parse(updateFitnessPreferencesSchema, {})).toEqual({});
  });

  it("rejects a unit outside the saved set", () => {
    expect(() =>
      parse(updateFitnessPreferencesSchema, { fitnessWeightUnit: "pounds" })
    ).toThrow(ValidationError);
    expect(() =>
      parse(updateFitnessPreferencesSchema, { fitnessElevationUnit: "feet" })
    ).toThrow(ValidationError);
  });
});

describe("fitness preference persistence", () => {
  it("writes only the units in the patch", () => {
    expect(fitnessPreferenceColumns({ fitnessWeightUnit: "lbs" })).toEqual({
      fitnessWeightUnit: "lbs",
    });
    expect(
      fitnessPreferenceColumns({
        fitnessDistanceUnit: "mi",
        fitnessElevationUnit: "ft",
      })
    ).toEqual({
      fitnessDistanceUnit: "mi",
      fitnessElevationUnit: "ft",
    });
    expect(fitnessPreferenceColumns({})).toEqual({});
  });

  it("treats a missing column as unsaved metric for display", () => {
    expect(fitnessPreferenceResponse(null)).toEqual({
      fitnessWeightUnit: "kg",
      fitnessDistanceUnit: "km",
      fitnessElevationUnit: "m",
      saved: unsetSaved,
    });
    expect(
      fitnessPreferenceResponse({
        fitnessWeightUnit: "lbs",
        fitnessDistanceUnit: null,
        fitnessElevationUnit: "ft",
      })
    ).toEqual({
      fitnessWeightUnit: "lbs",
      fitnessDistanceUnit: "km",
      fitnessElevationUnit: "ft",
      saved: {
        fitnessWeightUnit: true,
        fitnessDistanceUnit: false,
        fitnessElevationUnit: true,
      },
    });
  });

  it("maps stored columns onto summary display units", () => {
    expect(
      summaryUnitsFromColumns({
        distanceUnit: "mi",
        weightUnit: "lbs",
        elevationUnit: "ft",
      })
    ).toEqual({
      distanceUnit: "mi",
      weightUnit: "lbs",
      elevationUnit: "ft",
    });
    expect(summaryUnitsFromColumns({})).toEqual({
      distanceUnit: "km",
      weightUnit: "kg",
      elevationUnit: "m",
    });
  });
});

describe("the browser's copy of an account's units", () => {
  const answer =
    (units: object, saved = {}) =>
    async (_url: string, init?: { method?: string }) => {
      expect(init?.method ?? "GET").toBe("GET");
      return {
        ok: true,
        json: async () => ({ ...units, saved: { ...unsetSaved, ...saved } }),
      };
    };
  const down = async () => ({ ok: false, json: async () => ({}) });

  it("follows what the server has saved, without the metric fillers", async () => {
    const storage = new MemoryStorage();
    const units = await hydrateFitnessPreferences({
      storage,
      userId: "sam",
      fetchImpl: answer(
        {
          fitnessWeightUnit: "lbs",
          fitnessDistanceUnit: "km",
          fitnessElevationUnit: "m",
        },
        { fitnessWeightUnit: true }
      ),
    });
    expect(units).toEqual({
      fitnessWeightUnit: "lbs",
      fitnessDistanceUnit: "km",
      fitnessElevationUnit: "m",
    });
    expect(readLocalFitnessUnits(storage, "sam")).toEqual({
      fitnessWeightUnit: "lbs",
    });
  });

  it("is shown when the request fails, to that account only", async () => {
    const storage = new MemoryStorage();
    writeLocalFitnessUnits(storage, "sam", {
      fitnessWeightUnit: "lbs",
      fitnessDistanceUnit: null,
      fitnessElevationUnit: null,
    });
    for (const fetchImpl of [
      down,
      async () => {
        throw new Error("offline");
      },
    ]) {
      const as = (userId: string | null) =>
        hydrateFitnessPreferences({ storage, userId, fetchImpl });
      expect((await as("sam")).fitnessWeightUnit).toBe("lbs");
      // Unknown, and not metric: a guess would misread what is typed.
      await expect(as("alex")).rejects.toThrow("Couldn't load your units");
      await expect(as(null)).rejects.toThrow("Couldn't load your units");
    }
  });

  it("is used when the server takes too long", async () => {
    const storage = new MemoryStorage();
    writeLocalFitnessUnits(storage, "sam", {
      fitnessWeightUnit: "lbs",
      fitnessDistanceUnit: null,
      fitnessElevationUnit: null,
    });
    const units = await hydrateFitnessPreferences({
      storage,
      userId: "sam",
      timeLimitMs: 10,
      fetchImpl: (_url, init) =>
        new Promise((_resolve, reject) => {
          init?.signal?.addEventListener("abort", () =>
            reject(new Error("too long"))
          );
        }),
    });
    expect(units.fitnessWeightUnit).toBe("lbs");
  });

  it("is not kept while nobody is known to be signed in", async () => {
    const storage = new MemoryStorage();
    await hydrateFitnessPreferences({
      storage,
      userId: null,
      fetchImpl: answer(
        { fitnessWeightUnit: "lbs" },
        { fitnessWeightUnit: true }
      ),
    });
    expect(storage.getItem(FITNESS_UNITS_STORAGE_KEY)).toBeNull();
  });

  it("is ignored when it is corrupt", () => {
    const storage = new MemoryStorage();
    storage.setItem(FITNESS_UNITS_STORAGE_KEY, "{");
    expect(readLocalFitnessUnits(storage, "sam")).toBeNull();
    storage.setItem(
      FITNESS_UNITS_STORAGE_KEY,
      JSON.stringify({
        userId: "sam",
        fitnessWeightUnit: "stone",
        fitnessDistanceUnit: "mi",
      })
    );
    expect(readLocalFitnessUnits(storage, "sam")).toEqual({
      fitnessDistanceUnit: "mi",
    });
  });
});

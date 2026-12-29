/**
 * Fitness display units. Columns on `user_preferences` are the saved values.
 * Null means the user has not chosen yet. The browser keeps a copy of one
 * account's saved units, with that account's id, for when the server does not
 * answer. It is never sent back.
 */
import type { DistanceUnit } from "@/lib/fitness/distance";
import type { ElevationUnit } from "@/lib/fitness/elevation";
import type { WeightUnit } from "@/lib/fitness/weight";

export const FITNESS_UNITS_STORAGE_KEY = "kamille.fitness-units";

export type FitnessUnitSnapshot = {
  fitnessWeightUnit: WeightUnit;
  fitnessDistanceUnit: DistanceUnit;
  fitnessElevationUnit: ElevationUnit;
};

export type StoredFitnessUnits = {
  fitnessWeightUnit: WeightUnit | null;
  fitnessDistanceUnit: DistanceUnit | null;
  fitnessElevationUnit: ElevationUnit | null;
};

export type FitnessPreferencePatch = {
  fitnessWeightUnit?: WeightUnit;
  fitnessDistanceUnit?: DistanceUnit;
  fitnessElevationUnit?: ElevationUnit;
};

export type FitnessUnitColumns = {
  fitnessWeightUnit: string | null;
  fitnessDistanceUnit: string | null;
  fitnessElevationUnit: string | null;
};

export type FitnessPreferenceResponse = FitnessUnitSnapshot & {
  saved: {
    fitnessWeightUnit: boolean;
    fitnessDistanceUnit: boolean;
    fitnessElevationUnit: boolean;
  };
};

export type UnitPreferenceStorage = {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
};

const DEFAULT_UNITS: FitnessUnitSnapshot = {
  fitnessWeightUnit: "kg",
  fitnessDistanceUnit: "km",
  fitnessElevationUnit: "m",
};

export function normalizeWeightUnit(value: unknown): WeightUnit | null {
  return value === "kg" || value === "lbs" ? value : null;
}

export function normalizeDistanceUnit(value: unknown): DistanceUnit | null {
  return value === "km" || value === "mi" ? value : null;
}

export function normalizeElevationUnit(value: unknown): ElevationUnit | null {
  return value === "m" || value === "ft" ? value : null;
}

/**
 * Display units for emails and other server readers. An unset column stays
 * metric until the user saves a choice.
 */
export function summaryUnitsFromColumns(columns: {
  distanceUnit?: string | null;
  weightUnit?: string | null;
  elevationUnit?: string | null;
}): {
  distanceUnit: DistanceUnit;
  weightUnit: WeightUnit;
  elevationUnit: ElevationUnit;
} {
  return {
    distanceUnit: columns.distanceUnit === "mi" ? "mi" : "km",
    weightUnit: columns.weightUnit === "lbs" ? "lbs" : "kg",
    elevationUnit: columns.elevationUnit === "ft" ? "ft" : "m",
  };
}

export function fitnessPreferenceResponse(
  prefs: FitnessUnitColumns | null
): FitnessPreferenceResponse {
  const weight = normalizeWeightUnit(prefs?.fitnessWeightUnit);
  const distance = normalizeDistanceUnit(prefs?.fitnessDistanceUnit);
  const elevation = normalizeElevationUnit(prefs?.fitnessElevationUnit);
  return {
    fitnessWeightUnit: weight ?? "kg",
    fitnessDistanceUnit: distance ?? "km",
    fitnessElevationUnit: elevation ?? "m",
    saved: {
      fitnessWeightUnit: weight !== null,
      fitnessDistanceUnit: distance !== null,
      fitnessElevationUnit: elevation !== null,
    },
  };
}

/**
 * Columns to write for a patch. Omitted keys stay unset instead of becoming
 * the metric default.
 */
export function fitnessPreferenceColumns(
  patch: FitnessPreferencePatch
): Partial<FitnessUnitColumns> {
  const columns: Partial<FitnessUnitColumns> = {};
  if (patch.fitnessWeightUnit) {
    columns.fitnessWeightUnit = patch.fitnessWeightUnit;
  }
  if (patch.fitnessDistanceUnit) {
    columns.fitnessDistanceUnit = patch.fitnessDistanceUnit;
  }
  if (patch.fitnessElevationUnit) {
    columns.fitnessElevationUnit = patch.fitnessElevationUnit;
  }
  return columns;
}

function asRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  return value as Record<string, unknown>;
}

export function serverUnitsFromApi(data: unknown): {
  display: FitnessUnitSnapshot;
  stored: StoredFitnessUnits;
} {
  const record = asRecord(data);
  const saved = asRecord(record?.saved);
  const weight = normalizeWeightUnit(record?.fitnessWeightUnit);
  const distance = normalizeDistanceUnit(record?.fitnessDistanceUnit);
  const elevation = normalizeElevationUnit(record?.fitnessElevationUnit);
  // A response without `saved` is an older client payload. Treat a concrete
  // unit as chosen so we do not upload a local value over it.
  const weightSaved = saved
    ? saved.fitnessWeightUnit === true
    : weight !== null;
  const distanceSaved = saved
    ? saved.fitnessDistanceUnit === true
    : distance !== null;
  const elevationSaved = saved
    ? saved.fitnessElevationUnit === true
    : elevation !== null;
  const stored: StoredFitnessUnits = {
    fitnessWeightUnit: weightSaved ? weight : null,
    fitnessDistanceUnit: distanceSaved ? distance : null,
    fitnessElevationUnit: elevationSaved ? elevation : null,
  };
  return {
    stored,
    display: {
      fitnessWeightUnit: stored.fitnessWeightUnit ?? "kg",
      fitnessDistanceUnit: stored.fitnessDistanceUnit ?? "km",
      fitnessElevationUnit: stored.fitnessElevationUnit ?? "m",
    },
  };
}

/** This account's copy. One of another account, or of nobody, is not used. */
export function readLocalFitnessUnits(
  storage: UnitPreferenceStorage | null,
  userId: string | null
): Partial<FitnessUnitSnapshot> | null {
  if (!(storage && userId)) {
    return null;
  }
  try {
    const record = asRecord(
      JSON.parse(storage.getItem(FITNESS_UNITS_STORAGE_KEY) ?? "null")
    );
    if (record?.userId !== userId) {
      return null;
    }
    const units: Partial<FitnessUnitSnapshot> = {};
    const weight = normalizeWeightUnit(record.fitnessWeightUnit);
    const distance = normalizeDistanceUnit(record.fitnessDistanceUnit);
    const elevation = normalizeElevationUnit(record.fitnessElevationUnit);
    if (weight) {
      units.fitnessWeightUnit = weight;
    }
    if (distance) {
      units.fitnessDistanceUnit = distance;
    }
    if (elevation) {
      units.fitnessElevationUnit = elevation;
    }
    return units;
  } catch {
    return null;
  }
}

/** Keeps the units an account saved. Unset ones stay unset in the copy. */
export function writeLocalFitnessUnits(
  storage: UnitPreferenceStorage | null,
  userId: string | null,
  stored: StoredFitnessUnits
): void {
  if (!(storage && userId)) {
    return;
  }
  try {
    storage.setItem(
      FITNESS_UNITS_STORAGE_KEY,
      JSON.stringify({ ...stored, userId })
    );
  } catch {
    // Private mode and blocked storage should not break the settings screen.
  }
}

type FetchLike = (
  input: string,
  init?: { method?: string; signal?: AbortSignal }
) => Promise<{
  ok: boolean;
  json: () => Promise<unknown>;
}>;

/** A weak signal can leave a request without an answer for minutes. */
const TIME_LIMIT_MS = 8000;

/** This account's copy, filled up with metric for units it never chose. */
export function ownFitnessUnits(
  storage: UnitPreferenceStorage | null,
  userId: string | null
): FitnessUnitSnapshot | null {
  const own = readLocalFitnessUnits(storage, userId);
  return own && { ...DEFAULT_UNITS, ...own };
}

/**
 * Load a signed-in user's units. When the server does not answer, this
 * account's copy in the browser is used. Without one the units are unknown and
 * this throws: a guess would turn a weight typed in pounds into kilograms.
 */
export async function hydrateFitnessPreferences(input: {
  storage: UnitPreferenceStorage | null;
  /** Who is signed in; it may still be looked up while the units load. */
  userId: string | null | Promise<string | null>;
  fetchImpl?: FetchLike;
  timeLimitMs?: number;
}): Promise<FitnessUnitSnapshot> {
  const fetchImpl = input.fetchImpl ?? fetch;
  try {
    const response = await fetchImpl("/api/fitness/preferences", {
      // Older browsers have no such method, and then no limit.
      signal: AbortSignal.timeout?.(input.timeLimitMs ?? TIME_LIMIT_MS),
    });
    if (response.ok) {
      const { display, stored } = serverUnitsFromApi(await response.json());
      void Promise.resolve(input.userId).then((userId) =>
        writeLocalFitnessUnits(input.storage, userId, stored)
      );
      return display;
    }
  } catch {
    // The copy below may still know.
  }
  const own = ownFitnessUnits(input.storage, await input.userId);
  if (!own) {
    throw new Error("Couldn't load your units");
  }
  return own;
}

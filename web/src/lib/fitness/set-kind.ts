export const ACTIVITY_SET_TYPES = [
  "warmup",
  "normal",
  "dropset",
  "failure",
] as const;

export type ActivitySetType = (typeof ACTIVITY_SET_TYPES)[number];

const SET_TYPE_SET = new Set<string>(ACTIVITY_SET_TYPES);

export function isActivitySetType(value: string): value is ActivitySetType {
  return SET_TYPE_SET.has(value);
}

/**
 * Warm-up sets stay on the workout and do not count toward volume, records,
 * estimated one-rep max, or set totals. Null is a normal working set.
 */
export function isWorkingSet(setType: string | null | undefined): boolean {
  return setType !== "warmup";
}

/** Hevy's set `type`. Anything outside the known list is stored as null. */
export function storedHevySetType(
  value: string | null | undefined
): ActivitySetType | null {
  if (value == null) {
    return null;
  }
  const normalized = value.trim().toLowerCase();
  if (!normalized || !isActivitySetType(normalized)) {
    return null;
  }
  return normalized;
}

/** "W" for a warm-up, otherwise the working-set number within this list. */
export function displayedSetNumber(
  sets: ReadonlyArray<{ setType?: string | null }>,
  index: number
): string {
  if (!isWorkingSet(sets[index]?.setType)) {
    return "W";
  }
  let working = 0;
  for (let cursor = 0; cursor <= index; cursor += 1) {
    if (isWorkingSet(sets[cursor]?.setType)) {
      working += 1;
    }
  }
  return String(working);
}

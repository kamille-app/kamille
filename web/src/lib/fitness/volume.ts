/**
 * Volume calculation utilities for fitness workouts
 */

import { isWorkingSet } from "@/lib/fitness/set-kind";

type Set = {
  weightKg: string | number | null;
  reps: number | null;
  setType?: string | null;
};

/**
 * Compute total volume in kg from workout sets
 * Volume = sum(weight_kg * reps) for all sets where both weight and reps are present
 * @param sets Array of sets with weightKg and reps
 * @returns Total volume in kg, or 0 if no valid sets
 */
export function computeVolumeKg(sets: Set[] | null | undefined): number {
  if (!sets || sets.length === 0) {
    return 0;
  }

  return sets.reduce((total, set) => {
    if (!isWorkingSet(set.setType)) {
      return total;
    }
    // Handle null/undefined weight and reps
    if (set.weightKg == null || set.reps == null) {
      return total;
    }

    // Convert weightKg to number if it's a string (PostgreSQL numeric types)
    const weight =
      typeof set.weightKg === "string"
        ? Number.parseFloat(set.weightKg)
        : set.weightKg;
    const reps = set.reps;

    // Skip if weight is NaN or 0, or reps is 0
    if (Number.isNaN(weight) || weight === 0 || reps === 0) {
      return total;
    }

    return total + weight * reps;
  }, 0);
}

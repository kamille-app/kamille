/**
 * Transform raw DB rows to chart-ready series
 * Applies unit conversions and formatting
 */

import type { WeightUnit } from "@/lib/fitness/weight";
import {
  convertVolume,
  formatVolumeForDisplay,
  formatDurationDisplay,
} from "./units";
export type TimeseriesPoint = {
  ts: string; // ISO timestamp
  workouts: number;
  volume_kg?: number; // Strength view only
  duration_min: number;
  distance_m?: number; // Cardio view only
  elevation_gain_m?: number; // Cardio view only
  moving_time_min?: number; // Cardio view only
};

export type TopExercise = {
  exercise: string;
  volume_kg: number;
  sets: number;
};

export type SetsPerWorkoutBucket = {
  bucket: string;
  count: number;
};

/**
 * Transform timeseries data for chart display
 * Optionally converts volume to display units
 */
export function transformTimeseries(
  data: TimeseriesPoint[],
  unit: WeightUnit = "kg"
): Array<{
  ts: string;
  workouts: number;
  volume: number | null;
  volumeDisplay: string;
  durationMin: number | null;
  durationDisplay: string;
}> {
  return data.map((point) => {
    const volume = convertVolume(point.volume_kg ?? null, unit);
    return {
      ts: point.ts,
      workouts: point.workouts,
      volume,
      volumeDisplay: formatVolumeForDisplay(point.volume_kg ?? null, unit),
      durationMin: point.duration_min, // Already in minutes from DB
      durationDisplay: formatDurationDisplay(point.duration_min), // Already in minutes
    };
  });
}

/**
 * Transform top exercises for chart display
 */
export function transformTopExercises(
  data: Array<{ exercise: string; volume_kg: number }>,
  unit: WeightUnit = "kg"
): Array<{
  exercise: string;
  volume: number | null;
  volumeDisplay: string;
}> {
  return data.map((item) => {
    const volume = convertVolume(item.volume_kg, unit);
    return {
      exercise: item.exercise,
      volume,
      volumeDisplay: formatVolumeForDisplay(item.volume_kg, unit),
    };
  });
}

/**
 * Transform sets per workout buckets
 */
export function transformSetsPerWorkout(
  data: SetsPerWorkoutBucket[]
): SetsPerWorkoutBucket[] {
  return data.map((item) => ({
    bucket: item.bucket,
    count: item.count,
  }));
}

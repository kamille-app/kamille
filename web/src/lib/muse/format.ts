import { formatInTimeZone } from "date-fns-tz";
import type { DistanceUnit } from "@/lib/fitness/distance";
import { formatDistance } from "@/lib/fitness/distance";
import type { WeightUnit } from "@/lib/fitness/weight";
import { formatVolume } from "@/lib/fitness/weight";
import { contentBlock } from "@/lib/text/content-block";
import { cutText } from "@/lib/text/cut";
import {
  whoopScoreLabel,
  type WhoopAverages,
  type WhoopDayDetail,
  type WhoopDaySummary,
  type WhoopNapView,
  type WhoopSleepNeeded,
  type WhoopWorkoutView,
} from "./whoop";

export function displayName(user: {
  firstName: string | null;
  lastName: string | null;
  name: string;
}): string {
  if (user.firstName && user.lastName) {
    return `${user.firstName} ${user.lastName}`.trim();
  }
  return user.name;
}

export function formatSetDuration(
  durationSec: number | null | undefined
): string | null {
  if (!durationSec) {
    return null;
  }
  const total = Math.max(0, Math.round(durationSec));
  const minutes = Math.floor(total / 60);
  const seconds = total % 60;
  if (minutes > 0) {
    return `${minutes}m ${seconds}s`;
  }
  return `${seconds}s`;
}

export function formatDurationSec(
  durationSec: number | null | undefined
): string {
  if (
    durationSec === null ||
    durationSec === undefined ||
    Number.isNaN(durationSec)
  ) {
    return "-";
  }
  const total = Math.max(0, Math.round(durationSec));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  if (hours > 0) {
    return `${hours}h ${minutes}m`;
  }
  return `${minutes}m`;
}

export function formatActivityDistance(
  distanceM: number | null | undefined,
  unit: DistanceUnit
): string | null {
  if (distanceM === null || distanceM === undefined) {
    return null;
  }
  return formatDistance(distanceM, unit);
}

export function formatActivityVolume(
  volumeKg: number | null | undefined,
  unit: WeightUnit
): string | null {
  if (volumeKg === null || volumeKg === undefined) {
    return null;
  }
  return formatVolume(volumeKg, unit);
}

export function clipText(
  value: string | null | undefined,
  max: number
): string | null {
  if (!value) {
    return null;
  }
  if (value.length <= max) {
    return value;
  }
  return `${cutText(value, max - 1)}…`;
}

export type WorkoutSetLine = {
  setNumber: number;
  reps: number | null;
  weight: string | null;
  duration: string | null;
  distance: string | null;
  notes: string | null;
};

export function formatSetLine(set: WorkoutSetLine): string {
  const parts = [`${set.setNumber}.`];
  if (set.reps !== null) {
    parts.push(`${set.reps} reps`);
  }
  if (set.weight) {
    parts.push(set.weight);
  }
  if (set.duration) {
    parts.push(set.duration);
  }
  if (set.distance) {
    parts.push(set.distance);
  }
  const line = parts.join(" ");
  return set.notes ? `${line} (${set.notes})` : line;
}

export function formatMeasurementValue(measurement: {
  name: string;
  displayValue: string;
  displayUnit: string;
}): string {
  return `${measurement.name} ${measurement.displayValue} ${measurement.displayUnit}`;
}

export function formatMeasurementSummary(input: {
  latest: Array<{
    name: string;
    displayValue: string;
    displayUnit: string;
    recordedOn: string;
  }>;
  checkIns: Array<{
    recordedOn: string;
    notes: string | null;
    measurements: Array<{
      name: string;
      displayValue: string;
      displayUnit: string;
    }>;
  }>;
}): string {
  if (input.latest.length === 0 && input.checkIns.length === 0) {
    return "No measurements logged.";
  }
  const lines: string[] = [];
  if (input.latest.length > 0) {
    lines.push("Latest:");
    for (const measurement of input.latest) {
      lines.push(
        `${formatMeasurementValue(measurement)} on ${measurement.recordedOn}`
      );
    }
  }
  if (input.checkIns.length > 0) {
    lines.push("Recent check-ins:");
    for (const checkIn of input.checkIns) {
      const values = checkIn.measurements
        .map((measurement) => formatMeasurementValue(measurement))
        .join(", ");
      const notes = checkIn.notes ? ` (${clipText(checkIn.notes, 80)})` : "";
      lines.push(`${checkIn.recordedOn}: ${values}${notes}`);
    }
  }
  return lines.join("\n");
}

function compactNumber(value: number): string {
  const rounded = Math.round(value * 100) / 100;
  return String(rounded);
}

function formatWhoopEnergy(
  caloriesBurnedKcal: number | null,
  energyKj: number | null
): string | null {
  if (caloriesBurnedKcal == null) {
    return null;
  }
  const kilojoules = energyKj == null ? "" : ` (${compactNumber(energyKj)} kJ)`;
  return `estimated calories burned ${caloriesBurnedKcal} kcal${kilojoules}`;
}

export function formatWhoopDayLine(day: WhoopDaySummary): string {
  const parts = [
    `recovery ${whoopScoreLabel(day.recoveryScore, day.recoveryState, 0)}`,
  ];
  if (day.hrvMs != null) {
    parts.push(`HRV ${compactNumber(day.hrvMs)} ms`);
  }
  if (day.restingHr != null) {
    parts.push(`resting HR ${day.restingHr}`);
  }
  if (day.strain != null) {
    parts.push(`strain ${compactNumber(day.strain)}`);
  }
  const energy = formatWhoopEnergy(day.caloriesBurnedKcal, day.energyKj);
  if (energy) {
    parts.push(energy);
  }
  if (day.avgHr != null) {
    parts.push(`avg HR ${day.avgHr}`);
  }
  if (day.maxHr != null) {
    parts.push(`max HR ${day.maxHr}`);
  }
  if (day.steps != null) {
    parts.push(`${day.steps} steps`);
  }
  if (day.sleepStart || day.sleepEnd) {
    parts.push(
      `sleep ${day.sleepStart ?? "unknown"} to ${day.sleepEnd ?? "unknown"}`
    );
  }
  if (day.timeAsleepMin != null) {
    parts.push(`asleep ${day.timeAsleepMin} min`);
  }
  if (day.timeInBedMin != null) {
    parts.push(`in bed ${day.timeInBedMin} min`);
  }
  if (day.sleepPerformance != null) {
    parts.push(`sleep performance ${compactNumber(day.sleepPerformance)}%`);
  }
  if (day.sleepEfficiency != null) {
    parts.push(`efficiency ${compactNumber(day.sleepEfficiency)}%`);
  }
  if (day.sleepConsistency != null) {
    parts.push(`consistency ${compactNumber(day.sleepConsistency)}%`);
  }
  if (day.napCount > 0) {
    parts.push(`${day.napCount} ${day.napCount === 1 ? "nap" : "naps"}`);
  }
  if (day.workoutCount > 0) {
    parts.push(
      `${day.workoutCount} ${day.workoutCount === 1 ? "workout" : "workouts"}`
    );
  }
  return `${day.date}: ${parts.join(", ")}`;
}

export function formatWhoopAverages(averages: WhoopAverages): string | null {
  const parts: string[] = [];
  if (averages.recoveryScore != null) {
    parts.push(`recovery ${compactNumber(averages.recoveryScore)}`);
  }
  if (averages.hrvMs != null) {
    parts.push(`HRV ${compactNumber(averages.hrvMs)} ms`);
  }
  if (averages.restingHr != null) {
    parts.push(`resting HR ${compactNumber(averages.restingHr)}`);
  }
  if (averages.strain != null) {
    parts.push(`strain ${compactNumber(averages.strain)}`);
  }
  if (averages.timeAsleepMin != null) {
    parts.push(`asleep ${compactNumber(averages.timeAsleepMin)} min`);
  }
  if (averages.steps != null) {
    parts.push(`${compactNumber(averages.steps)} steps`);
  }
  if (averages.caloriesBurnedKcal != null) {
    parts.push(
      `estimated calories burned ${compactNumber(averages.caloriesBurnedKcal)} kcal`
    );
  }
  if (parts.length === 0) {
    return null;
  }
  return `Averages: ${parts.join(", ")}.`;
}

export function formatWhoopDayList(input: {
  connected: boolean;
  lastSyncedAt: string | null;
  days: WhoopDaySummary[];
  averages: WhoopAverages;
}): string {
  if (!input.connected && input.days.length === 0) {
    return "Whoop is not connected.";
  }
  if (input.days.length === 0) {
    return "No Whoop days in that range.";
  }
  const synced = input.lastSyncedAt
    ? ` Last synced ${input.lastSyncedAt}.`
    : "";
  const lead = input.connected
    ? `Whoop is connected.${synced}`
    : "Whoop is not connected. Showing saved days.";
  const averages = formatWhoopAverages(input.averages);
  return [
    lead,
    contentBlock(input.days.map((day) => formatWhoopDayLine(day))),
    ...(averages ? [averages] : []),
  ].join("\n");
}

function formatSleepNeeded(needed: WhoopSleepNeeded | null): string | null {
  if (!needed) {
    return null;
  }
  const parts: string[] = [];
  if (needed.baselineMin != null) {
    parts.push(`baseline ${needed.baselineMin} min`);
  }
  if (needed.sleepDebtMin != null) {
    parts.push(`sleep debt ${needed.sleepDebtMin} min`);
  }
  if (needed.recentStrainMin != null) {
    parts.push(`recent strain ${needed.recentStrainMin} min`);
  }
  if (needed.recentNapMin != null) {
    parts.push(`recent naps ${needed.recentNapMin} min`);
  }
  if (parts.length === 0) {
    return null;
  }
  return `Sleep needed: ${parts.join(", ")}.`;
}

function formatWhoopNap(nap: WhoopNapView): string {
  const performance =
    nap.performance == null
      ? ""
      : `, performance ${compactNumber(nap.performance)}%`;
  return `Nap ${nap.start} to ${nap.end ?? "unknown"}${performance}.`;
}

export function formatWhoopWorkoutLine(
  workout: WhoopWorkoutView & { distance: string | null }
): string {
  const parts = [
    `${workout.sport} ${workout.start} to ${workout.end ?? "unknown"}`,
  ];
  if (workout.strain != null) {
    parts.push(`strain ${compactNumber(workout.strain)}`);
  }
  if (workout.avgHr != null) {
    parts.push(`avg HR ${workout.avgHr}`);
  }
  if (workout.maxHr != null) {
    parts.push(`max HR ${workout.maxHr}`);
  }
  const energy = formatWhoopEnergy(
    workout.caloriesBurnedKcal,
    workout.energyKj
  );
  if (energy) {
    parts.push(energy);
  }
  if (workout.distance) {
    const meters =
      workout.distanceM == null
        ? ""
        : ` (${compactNumber(workout.distanceM)} m)`;
    parts.push(`${workout.distance}${meters}`);
  } else if (workout.distanceM != null) {
    parts.push(`${compactNumber(workout.distanceM)} m`);
  }
  return parts.join(", ");
}

/** What Whoop names, such as the sport, is in a marked block. */
export function formatWhoopDayDetail(input: {
  date: string;
  connected: boolean;
  lastSyncedAt: string | null;
  distanceUnit: DistanceUnit;
  cycles: WhoopDayDetail[];
}): string {
  if (!input.connected && input.cycles.length === 0) {
    return "Whoop is not connected.";
  }
  if (input.cycles.length === 0) {
    return `No Whoop day for ${input.date}.`;
  }
  const blocks = input.cycles.map((cycle) => {
    const lines = [formatWhoopDayLine(cycle)];
    if (cycle.strainState && cycle.strainState !== "SCORED") {
      lines.push(
        `Strain state ${cycle.strainState.replaceAll("_", " ").toLowerCase()}.`
      );
    }
    if (cycle.sleepState && cycle.sleepState !== "SCORED") {
      lines.push(
        `Sleep state ${cycle.sleepState.replaceAll("_", " ").toLowerCase()}.`
      );
    }
    const stages = [
      cycle.awakeMin == null ? null : `awake ${cycle.awakeMin} min`,
      cycle.lightMin == null ? null : `light ${cycle.lightMin} min`,
      cycle.slowWaveMin == null ? null : `slow wave ${cycle.slowWaveMin} min`,
      cycle.remMin == null ? null : `REM ${cycle.remMin} min`,
      cycle.noDataMin == null ? null : `no data ${cycle.noDataMin} min`,
    ].filter((part): part is string => part !== null);
    if (stages.length > 0) {
      lines.push(`Sleep stages: ${stages.join(", ")}.`);
    }
    const sleepFacts = [
      cycle.respiratoryRate == null
        ? null
        : `respiratory rate ${compactNumber(cycle.respiratoryRate)}`,
      cycle.disturbanceCount == null
        ? null
        : `${cycle.disturbanceCount} disturbances`,
      cycle.sleepCycleCount == null
        ? null
        : `${cycle.sleepCycleCount} sleep cycles`,
    ].filter((part): part is string => part !== null);
    if (sleepFacts.length > 0) {
      lines.push(`${sleepFacts.join(", ")}.`);
    }
    const needed = formatSleepNeeded(cycle.sleepNeeded);
    if (needed) {
      lines.push(needed);
    }
    const recoveryFacts = [
      cycle.spo2 == null ? null : `SpO2 ${compactNumber(cycle.spo2)}%`,
      cycle.skinTempC == null
        ? null
        : `skin temperature ${compactNumber(cycle.skinTempC)} C`,
      cycle.calibrating == null
        ? null
        : `calibrating ${cycle.calibrating ? "yes" : "no"}`,
    ].filter((part): part is string => part !== null);
    if (recoveryFacts.length > 0) {
      lines.push(`${recoveryFacts.join(", ")}.`);
    }
    for (const nap of cycle.naps) {
      lines.push(formatWhoopNap(nap));
    }
    for (const workout of cycle.workouts) {
      lines.push(
        formatWhoopWorkoutLine({
          ...workout,
          distance: formatActivityDistance(
            workout.distanceM,
            input.distanceUnit
          ),
        })
      );
    }
    return lines.join("\n");
  });
  const synced = input.lastSyncedAt
    ? ` Last synced ${input.lastSyncedAt}.`
    : "";
  const lead = input.connected
    ? `Whoop is connected.${synced}`
    : "Whoop is not connected. Showing saved days.";
  return `${lead}\n${contentBlock(blocks.join("\n\n"))}`;
}

/**
 * An instant on the clock of `zone`, with its offset, such as
 * `2026-12-05T20:30:00.000-05:00`. Written in UTC, a model takes it for the
 * next day.
 */
export function toLocalIso(
  value: Date | string | null | undefined,
  zone: string
): string | null {
  if (!value) {
    return null;
  }
  const date = value instanceof Date ? value : new Date(value);
  if (Number.isNaN(date.getTime())) {
    return null;
  }
  return formatInTimeZone(date, zone, "yyyy-MM-dd'T'HH:mm:ss.SSSXXX");
}

/** `2026-12-05 20:30` in a sentence, which names the zone after it. */
export function formatLocalTime(value: Date | string, zone: string): string {
  return formatInTimeZone(value, zone, "yyyy-MM-dd HH:mm");
}

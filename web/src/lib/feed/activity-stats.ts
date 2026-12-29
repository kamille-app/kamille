import {
  convertDistance,
  formatPace,
  type DistanceUnit,
} from "@/lib/fitness/distance";
import { convertElevation, type ElevationUnit } from "@/lib/fitness/elevation";

export type StatPart = { value: string; unit: string | null };

export type ActivityStat = {
  key: "distance" | "time" | "pace" | "speed" | "elevation";
  label: string;
  /** Numbers with their units, such as [1 h] [42 m], drawn large then small. */
  parts: StatPart[];
};

type StatInput = {
  sport: string;
  distanceM: number | null;
  durationSec: number | null;
  elevationGainM: number | null;
};

const PACE_SPORTS = new Set(["run", "walk", "hike"]);
const SPEED_SPORTS = new Set(["ride"]);
const SECONDS_PER_HOUR = 3600;
const SECONDS_PER_MINUTE = 60;

function isPositive(value: number | null): value is number {
  return value != null && Number.isFinite(value) && value > 0;
}

/** "42 min" under an hour, "1 h 05 m" from an hour up. */
export function formatActivityDuration(durationSec: number): StatPart[] {
  const totalMinutes = Math.round(durationSec / SECONDS_PER_MINUTE);
  if (totalMinutes < 60) {
    return [{ value: String(totalMinutes), unit: "min" }];
  }
  const hours = Math.floor(totalMinutes / 60);
  const minutes = totalMinutes % 60;
  return [
    { value: String(hours), unit: "h" },
    { value: String(minutes).padStart(2, "0"), unit: "m" },
  ];
}

/** Plain text for a stat, such as "8.2 km" or "1 h 05 m". */
export function statText(stat: ActivityStat): string {
  return stat.parts
    .map((part) => (part.unit ? `${part.value} ${part.unit}` : part.value))
    .join(" ");
}

/**
 * The few numbers that describe an activity, in the order the feed shows
 * them: distance, time, then pace (on foot) or speed (on a bike), then
 * elevation gain. Missing or zero measurements are left out.
 */
export function activityStats(
  activity: StatInput,
  distanceUnit: DistanceUnit,
  elevationUnit: ElevationUnit
): ActivityStat[] {
  const stats: ActivityStat[] = [];
  const sport = activity.sport.trim().toLowerCase();
  const { distanceM, durationSec, elevationGainM } = activity;

  if (isPositive(distanceM)) {
    stats.push({
      key: "distance",
      label: "Distance",
      parts: [
        {
          value: convertDistance(distanceM, distanceUnit).toFixed(1),
          unit: distanceUnit,
        },
      ],
    });
  }
  if (isPositive(durationSec)) {
    stats.push({
      key: "time",
      label: "Time",
      parts: formatActivityDuration(durationSec),
    });
  }
  if (PACE_SPORTS.has(sport)) {
    const pace = formatPace(distanceM, durationSec, distanceUnit);
    if (pace) {
      const [value, unit] = pace.split("/");
      stats.push({
        key: "pace",
        label: "Pace",
        parts: [{ value, unit: `/${unit}` }],
      });
    }
  } else if (
    SPEED_SPORTS.has(sport) &&
    isPositive(distanceM) &&
    isPositive(durationSec)
  ) {
    const speed =
      convertDistance(distanceM, distanceUnit) /
      (durationSec / SECONDS_PER_HOUR);
    stats.push({
      key: "speed",
      label: "Speed",
      parts: [
        {
          value: speed.toFixed(1),
          unit: distanceUnit === "mi" ? "mph" : "km/h",
        },
      ],
    });
  }
  if (isPositive(elevationGainM)) {
    stats.push({
      key: "elevation",
      label: "Elevation",
      parts: [
        {
          value: Math.round(
            convertElevation(elevationGainM, elevationUnit)
          ).toLocaleString("en-US"),
          unit: elevationUnit,
        },
      ],
    });
  }
  return stats;
}

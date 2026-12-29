/**
 * Shape altitude samples into an elevation-vs-distance (or sample-index) series.
 * Never invents elevation — returns null when no real altitude stream exists.
 */

export type ElevationSample = {
  /** Distance along the route in meters when known; otherwise sample index. */
  distanceM: number;
  /** Altitude in meters. */
  elevationM: number;
};

export type ElevationProfileSeries = {
  samples: ElevationSample[];
  /** True when distance values are cumulative meters; false when index-based. */
  hasDistance: boolean;
};

type AltitudeLike = {
  type?: string;
  data?: unknown;
  altitude?: unknown;
};

/**
 * Pull a real altitude series from Strava-style detail JSON when present.
 * Supports:
 * - `streams.altitude.data` / `streams.distance.data`
 * - top-level `altitude` / `distance` arrays
 * - array of stream objects with `type: "altitude" | "distance"`
 */
export function extractAltitudeStream(
  detailJson: unknown
): ElevationProfileSeries | null {
  if (!detailJson || typeof detailJson !== "object") return null;

  const root = detailJson as Record<string, unknown>;

  const fromStreamsObject = pickFromStreamsObject(root.streams);
  if (fromStreamsObject) return fromStreamsObject;

  const fromTopLevel = pairAltitudeDistance(root.altitude, root.distance);
  if (fromTopLevel) return fromTopLevel;

  if (Array.isArray(root.streams)) {
    return pickFromStreamsArray(root.streams);
  }

  return null;
}

function pickFromStreamsObject(
  streams: unknown
): ElevationProfileSeries | null {
  if (!streams || typeof streams !== "object" || Array.isArray(streams)) {
    return null;
  }
  const record = streams as Record<string, AltitudeLike>;
  const altitude = record.altitude?.data ?? record.altitude;
  const distance = record.distance?.data ?? record.distance;
  return pairAltitudeDistance(altitude, distance);
}

function pickFromStreamsArray(
  streams: unknown[]
): ElevationProfileSeries | null {
  let altitude: unknown;
  let distance: unknown;

  for (const stream of streams) {
    if (!stream || typeof stream !== "object") continue;
    const item = stream as AltitudeLike;
    if (item.type === "altitude") altitude = item.data;
    if (item.type === "distance") distance = item.data;
  }

  return pairAltitudeDistance(altitude, distance);
}

function pairAltitudeDistance(
  altitude: unknown,
  distance: unknown
): ElevationProfileSeries | null {
  if (!Array.isArray(altitude) || altitude.length < 2) return null;

  const elevations = altitude
    .map((value) => (typeof value === "number" ? value : Number.NaN))
    .filter((value) => Number.isFinite(value));

  if (elevations.length < 2) return null;

  const distances = Array.isArray(distance)
    ? distance.map((value) => (typeof value === "number" ? value : Number.NaN))
    : null;

  const hasDistance =
    distances !== null &&
    distances.length === elevations.length &&
    distances.every((value) => Number.isFinite(value));

  const samples: ElevationSample[] = elevations.map((elevationM, index) => ({
    elevationM,
    distanceM: hasDistance ? distances![index]! : index,
  }));

  return { samples, hasDistance };
}

/**
 * Downsample a dense stream for charting while keeping first/last points.
 */
export function downsampleElevationSeries(
  series: ElevationProfileSeries,
  maxPoints = 200
): ElevationProfileSeries {
  const { samples, hasDistance } = series;
  if (samples.length <= maxPoints) return series;

  const step = (samples.length - 1) / (maxPoints - 1);
  const picked: ElevationSample[] = [];
  for (let i = 0; i < maxPoints; i++) {
    const index = Math.round(i * step);
    picked.push(samples[index]!);
  }
  // Ensure last sample is exact.
  picked[picked.length - 1] = samples[samples.length - 1]!;
  return { samples: picked, hasDistance };
}

import type { LatLng } from "./decode-polyline";

export type LatLngBounds = {
  minLat: number;
  maxLat: number;
  minLng: number;
  maxLng: number;
};

/** Axis-aligned bounds for a list of [lat, lng] points. */
export function polylineBounds(points: LatLng[]): LatLngBounds | null {
  if (points.length === 0) return null;

  let minLat = points[0]![0];
  let maxLat = points[0]![0];
  let minLng = points[0]![1];
  let maxLng = points[0]![1];

  for (let i = 1; i < points.length; i++) {
    const [lat, lng] = points[i]!;
    if (lat < minLat) minLat = lat;
    if (lat > maxLat) maxLat = lat;
    if (lng < minLng) minLng = lng;
    if (lng > maxLng) maxLng = lng;
  }

  return { minLat, maxLat, minLng, maxLng };
}

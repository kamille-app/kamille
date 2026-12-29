import { decodePolyline, type LatLng } from "./decode-polyline";
import { polylineBounds } from "./polyline-bounds";

export type PolylineSvgPathOptions = {
  /** SVG viewBox width. */
  width?: number;
  /** SVG viewBox height. */
  height?: number;
  /** Padding inside the viewBox so the stroke is not clipped. */
  padding?: number;
};

/**
 * Build an SVG path `d` for an encoded polyline, scaled into a viewBox.
 * Returns null when fewer than two points decode.
 */
export function polylineToSvgPath(
  encoded: string,
  options: PolylineSvgPathOptions = {}
): { d: string; width: number; height: number } | null {
  const points = decodePolyline(encoded);
  return pointsToSvgPath(points, options);
}

export function pointsToSvgPath(
  points: LatLng[],
  options: PolylineSvgPathOptions = {}
): { d: string; width: number; height: number } | null {
  if (points.length < 2) return null;

  const width = options.width ?? 160;
  const height = options.height ?? 80;
  const padding = options.padding ?? 6;

  const bounds = polylineBounds(points);
  if (!bounds) return null;

  const latSpan = Math.max(bounds.maxLat - bounds.minLat, 1e-9);
  const lngSpan = Math.max(bounds.maxLng - bounds.minLng, 1e-9);
  const drawableWidth = Math.max(width - padding * 2, 1);
  const drawableHeight = Math.max(height - padding * 2, 1);

  // Keep aspect ratio inside the drawable area (north-up: lat → y inverted).
  const scale = Math.min(drawableWidth / lngSpan, drawableHeight / latSpan);
  const offsetX =
    padding + (drawableWidth - lngSpan * scale) / 2 - bounds.minLng * scale;
  const offsetY =
    padding + (drawableHeight - latSpan * scale) / 2 + bounds.maxLat * scale;

  const commands: string[] = [];
  for (let i = 0; i < points.length; i++) {
    const [lat, lng] = points[i]!;
    const x = offsetX + lng * scale;
    const y = offsetY - lat * scale;
    commands.push(`${i === 0 ? "M" : "L"}${x.toFixed(2)} ${y.toFixed(2)}`);
  }

  return { d: commands.join(" "), width, height };
}

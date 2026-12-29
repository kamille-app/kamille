/**
 * Decode a Google Encoded Polyline into [lat, lng] pairs.
 * @see https://developers.google.com/maps/documentation/utilities/polylinealgorithm
 */
export type LatLng = [number, number];

export function decodePolyline(encoded: string): LatLng[] {
  if (!encoded) return [];

  const coordinates: LatLng[] = [];
  let index = 0;
  let lat = 0;
  let lng = 0;

  while (index < encoded.length) {
    let shift = 0;
    let result = 0;
    let byte: number;

    do {
      byte = encoded.charCodeAt(index++) - 63;
      result |= (byte & 0x1f) << shift;
      shift += 5;
    } while (byte >= 0x20);

    const deltaLat = result & 1 ? ~(result >> 1) : result >> 1;
    lat += deltaLat;

    shift = 0;
    result = 0;

    do {
      byte = encoded.charCodeAt(index++) - 63;
      result |= (byte & 0x1f) << shift;
      shift += 5;
    } while (byte >= 0x20);

    const deltaLng = result & 1 ? ~(result >> 1) : result >> 1;
    lng += deltaLng;

    coordinates.push([lat / 1e5, lng / 1e5]);
  }

  return coordinates;
}

/** Convert [lat, lng] pairs to GeoJSON [lng, lat] positions. */
export function toGeoJsonPositions(points: LatLng[]): [number, number][] {
  return points.map(([lat, lng]) => [lng, lat]);
}

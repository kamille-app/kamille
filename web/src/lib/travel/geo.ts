type Ring = [number, number][];
type Shape =
  | { type: "Polygon"; coordinates: Ring[] }
  | { type: "MultiPolygon"; coordinates: Ring[][] };
/** Countries or states. Gibraltar has no shape, only a dot. */
export type Areas<P> = {
  type: "FeatureCollection";
  features: { type: "Feature"; properties: P; geometry: Shape | null }[];
};

function inRing(ring: Ring, x: number, y: number): boolean {
  let inside = false;
  for (let i = 0, j = ring.length - 1; i < ring.length; j = i++) {
    const [xi, yi] = ring[i]!;
    const [xj, yj] = ring[j]!;
    if (yi > y !== yj > y && x < ((xj - xi) * (y - yi)) / (yj - yi) + xi) {
      inside = !inside;
    }
  }
  return inside;
}

function contains(shape: Shape, x: number, y: number): boolean {
  const polygons =
    shape.type === "Polygon" ? [shape.coordinates] : shape.coordinates;
  return polygons.some(
    ([outer, ...holes]) =>
      outer !== undefined &&
      inRing(outer, x, y) &&
      !holes.some((hole) => inRing(hole, x, y))
  );
}

/** What is at this position, or null at sea. */
export function areaAt<P>(
  areas: Areas<P>,
  longitude: number,
  latitude: number
): P | null {
  return (
    areas.features.find(
      ({ geometry }) => geometry && contains(geometry, longitude, latitude)
    )?.properties ?? null
  );
}

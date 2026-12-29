import { useEffect, useRef, useState } from "react";
import { ChartFailureNote } from "@/components/fitness/ChartFailureNote";
import { ErrorBoundary } from "@/components/ErrorBoundary";
import { ClientOnly } from "@/lib/analytics/client-only";
import { decodePolyline, toGeoJsonPositions } from "@/lib/geo/decode-polyline";

type RouteMapProps = {
  polyline: string;
  className?: string;
};

const STYLE_URL = "https://tiles.openfreemap.org/styles/dark";
const ROUTE_SOURCE_ID = "route";
const ROUTE_LAYER_ID = "route-line";
const ENDPOINTS_SOURCE_ID = "route-endpoints";
const START_LAYER_ID = "route-start";
const END_LAYER_ID = "route-end";
/** Bright accent visible on OpenFreeMap dark basemap */
const ROUTE_LINE_COLOR = "#fc4c02";
const START_MARKER_COLOR = "#22c55e";
const END_MARKER_COLOR = "#f8fafc";

function RouteMapInner({ polyline, className }: RouteMapProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const [status, setStatus] = useState<"ready" | "empty" | "error">(() =>
    decodePolyline(polyline).length >= 2 ? "ready" : "empty"
  );

  useEffect(() => {
    const points = decodePolyline(polyline);
    if (points.length < 2) {
      setStatus("empty");
      return;
    }

    setStatus("ready");

    // Wait a tick so the map container mounts after status flips to ready.
    let cancelled = false;
    let map: import("maplibre-gl").Map | null = null;
    const coordinates = toGeoJsonPositions(points);
    const startCoord = coordinates[0]!;
    const endCoord = coordinates[coordinates.length - 1]!;

    const frame = requestAnimationFrame(() => {
      const container = containerRef.current;
      if (!container || cancelled) return;

      void (async () => {
        try {
          const { Map, LngLatBounds, setWorkerUrl } =
            await import("maplibre-gl");
          const workerUrl = (
            await import("maplibre-gl/dist/maplibre-gl-worker.mjs?worker&url")
          ).default;
          await import("maplibre-gl/dist/maplibre-gl.css");
          setWorkerUrl(workerUrl);

          if (cancelled || !containerRef.current) return;

          const bounds = coordinates.reduce(
            (acc, coord) => acc.extend(coord),
            new LngLatBounds(startCoord, startCoord)
          );

          map = new Map({
            container: containerRef.current,
            style: STYLE_URL,
            // Default attribution control stays enabled for OpenFreeMap.
            interactive: true,
          });

          map.on("load", () => {
            if (!map || cancelled) return;

            map.addSource(ROUTE_SOURCE_ID, {
              type: "geojson",
              data: {
                type: "Feature",
                properties: {},
                geometry: {
                  type: "LineString",
                  coordinates,
                },
              },
            });

            map.addLayer({
              id: ROUTE_LAYER_ID,
              type: "line",
              source: ROUTE_SOURCE_ID,
              layout: {
                "line-join": "round",
                "line-cap": "round",
              },
              paint: {
                "line-color": ROUTE_LINE_COLOR,
                "line-width": 3.5,
                "line-opacity": 0.95,
              },
            });

            map.addSource(ENDPOINTS_SOURCE_ID, {
              type: "geojson",
              data: {
                type: "FeatureCollection",
                features: [
                  {
                    type: "Feature",
                    properties: { role: "start", label: "Start" },
                    geometry: {
                      type: "Point",
                      coordinates: startCoord,
                    },
                  },
                  {
                    type: "Feature",
                    properties: { role: "end", label: "End" },
                    geometry: {
                      type: "Point",
                      coordinates: endCoord,
                    },
                  },
                ],
              },
            });

            map.addLayer({
              id: START_LAYER_ID,
              type: "circle",
              source: ENDPOINTS_SOURCE_ID,
              filter: ["==", ["get", "role"], "start"],
              paint: {
                "circle-radius": 7,
                "circle-color": START_MARKER_COLOR,
                "circle-stroke-width": 2,
                "circle-stroke-color": "#0f172a",
              },
            });

            map.addLayer({
              id: END_LAYER_ID,
              type: "circle",
              source: ENDPOINTS_SOURCE_ID,
              filter: ["==", ["get", "role"], "end"],
              paint: {
                "circle-radius": 7,
                "circle-color": END_MARKER_COLOR,
                "circle-stroke-width": 2,
                "circle-stroke-color": ROUTE_LINE_COLOR,
              },
            });

            map.fitBounds(bounds, {
              padding: 40,
              maxZoom: 15,
              duration: 0,
            });
          });
        } catch {
          if (!cancelled) {
            setStatus("error");
          }
        }
      })();
    });

    return () => {
      cancelled = true;
      cancelAnimationFrame(frame);
      map?.remove();
      map = null;
    };
  }, [polyline]);

  if (status !== "ready") {
    return (
      <div
        className={`flex h-72 items-center justify-center rounded-lg bg-muted ${className ?? ""}`}
      >
        <p className="text-muted-foreground text-sm">
          {status === "error"
            ? "Unable to load map"
            : "Route geometry unavailable"}
        </p>
      </div>
    );
  }

  return (
    <div
      ref={containerRef}
      className={`h-72 overflow-hidden rounded-lg ${className ?? ""}`}
      role="group"
      aria-label="Activity route map with start and end markers"
    />
  );
}

/** A failure while drawing shows a short note instead of taking down the page. */
export function RouteMap(props: RouteMapProps) {
  return (
    <ErrorBoundary
      fallback={() => (
        <ChartFailureNote className={props.className}>
          Couldn't draw the route map.
        </ChartFailureNote>
      )}
    >
      <ClientOnly>
        <RouteMapInner {...props} />
      </ClientOnly>
    </ErrorBoundary>
  );
}

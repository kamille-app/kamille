import type { GeoJSONSource, Map as MapLibre } from "maplibre-gl";
import { Globe2, Map as MapIcon, Minus, Plus } from "lucide-react";
import {
  type ReactNode,
  type Ref,
  useEffect,
  useImperativeHandle,
  useRef,
  useState,
} from "react";
import { Button } from "@/components/ui/button";
import { loadMapLibre } from "@/lib/geo/load-maplibre";
import type { SharedTravel, Visited } from "@/lib/travel/model";
import { countryOf, type World } from "@/lib/travel/world";
import { cn } from "@/lib/utils";

type Look = {
  sea: string;
  land: string;
  line: string;
  been: string;
  beenLine: string;
  pin: string;
  needle: string;
  text: string;
  halo: string;
};
/** The map can't read the app's CSS colours, so they are written out here. */
export const LOOKS: Record<"light" | "dark", Look> = {
  light: {
    sea: "#d5e4f5",
    land: "#fbfcfe",
    line: "#b4c2d6",
    been: "#2f6fdb",
    beenLine: "#ffffff",
    pin: "#e5531a",
    needle: "#5b6474",
    text: "#1d2433",
    halo: "#ffffff",
  },
  dark: {
    sea: "#101a2c",
    land: "#2b374c",
    line: "#4b5a75",
    been: "#5b9df5",
    beenLine: "#14203a",
    pin: "#ff8a4c",
    needle: "#c3ccda",
    text: "#f1f4fa",
    halo: "#101a2c",
  },
};

export type Spot = { latitude: number; longitude: number };
export type Picked =
  | { kind: "place"; id: string }
  | ({ kind: "country" | "state"; id: string } & Spot);

/** The theme's class on the page, which the theme menu can change. */
function useDarkMode(): boolean {
  const { classList } = document.documentElement;
  const [dark, setDark] = useState(() => classList.contains("dark"));
  useEffect(() => {
    const read = () => setDark(classList.contains("dark"));
    const seen = new MutationObserver(read);
    seen.observe(document.documentElement, { attributeFilter: ["class"] });
    read();
    return () => seen.disconnect();
  }, [classList]);
  return dark;
}

export type TravelMapHandle = {
  goTo: (spot: Spot) => void;
};

/** The zoom from which states can be told apart and tapped. */
const STATES_FROM = 2.4;

/** A thumbtack: a round head on a needle whose tip is the place. */
function tack(look: Look): ImageData {
  const canvas = document.createElement("canvas");
  canvas.width = 72;
  canvas.height = 96;
  const c = canvas.getContext("2d")!;
  c.fillStyle = look.needle;
  c.beginPath();
  c.moveTo(32, 48);
  c.lineTo(40, 48);
  c.lineTo(36.8, 95);
  c.lineTo(35.2, 95);
  c.fill();
  c.fillStyle = look.pin;
  c.strokeStyle = look.halo;
  c.lineWidth = 5;
  c.beginPath();
  c.arc(36, 32, 25, 0, Math.PI * 2);
  c.stroke();
  c.fill();
  c.fillStyle = "rgba(255,255,255,0.55)";
  c.beginPath();
  c.ellipse(28, 23, 8, 6, -0.7, 0, Math.PI * 2);
  c.fill();
  return c.getImageData(0, 0, 72, 96);
}

const pins = (places: SharedTravel["places"]) => ({
  type: "FeatureCollection" as const,
  features: places.map((place) => ({
    type: "Feature" as const,
    properties: { id: place.id, name: place.name },
    geometry: {
      type: "Point" as const,
      coordinates: [place.longitude, place.latitude],
    },
  })),
});

export function TravelMap({
  world,
  places,
  been: { countries, states },
  picked,
  onPick,
  label,
  ref,
  className,
  boxClassName,
  children,
}: {
  world: World;
  places: SharedTravel["places"];
  been: Visited;
  picked: Picked | null;
  onPick: (picked: Picked | null) => void;
  /** What a screen reader says: the picture itself has no text. */
  label: string;
  ref?: Ref<TravelMapHandle>;
  className?: string;
  /** Sets the height of the map. */
  boxClassName: string;
  /** Over the map where there is room, and under it on a phone. */
  children?: ReactNode;
}) {
  const dark = useDarkMode();
  const box = useRef<HTMLDivElement>(null);
  const [map, setMap] = useState<MapLibre | null>(null);
  const [failed, setFailed] = useState(false);
  const [globe, setGlobe] = useState(false);
  const pick = useRef(onPick);
  pick.current = onPick;
  const look = LOOKS[dark ? "dark" : "light"];
  const firstLook = useRef(look);

  /** The whole world, as large as the box allows. */
  const home = (round: boolean) => {
    const { clientWidth: w, clientHeight: h } = box.current!;
    return round
      ? {
          center: [-30, 28] as [number, number],
          // A globe is drawn larger the further its middle is from the equator.
          zoom: Math.log2(
            (Math.min(w, h) * 0.92 * Math.PI * Math.cos((28 * Math.PI) / 180)) /
              512
          ),
        }
      : {
          center: [8, 28] as [number, number],
          zoom: Math.log2(Math.max(w, h) / 512),
        };
  };

  useEffect(() => {
    let live: MapLibre | null = null;
    let gone = false;
    void (async () => {
      try {
        const { Map } = await loadMapLibre();
        if (gone || !box.current) return;
        const paint = firstLook.current;
        live = new Map({
          container: box.current,
          ...home(false),
          minZoom: -1,
          maxZoom: 7,
          pitchWithRotate: false,
          dragRotate: false,
          attributionControl: false,
          style: {
            version: 8,
            projection: { type: "mercator" },
            sources: {
              countries: {
                type: "geojson",
                data: world.countries as never,
                promoteId: "id",
              },
              states: {
                type: "geojson",
                data: world.states as never,
                promoteId: "id",
              },
              small: {
                type: "geojson",
                promoteId: "id",
                data: {
                  type: "FeatureCollection",
                  features: [...world.countryById.values()].flatMap(
                    ({ id, dot }) =>
                      dot
                        ? {
                            type: "Feature",
                            properties: { id },
                            geometry: { type: "Point", coordinates: dot },
                          }
                        : []
                  ),
                },
              },
              places: { type: "geojson", data: pins([]) },
            },
            layers: [
              {
                id: "sea",
                type: "background",
                paint: { "background-color": paint.sea },
              },
              {
                id: "land",
                type: "fill",
                source: "countries",
                paint: { "fill-color": paint.land },
              },
              {
                id: "been",
                type: "fill",
                source: "countries",
                paint: {
                  "fill-color": paint.been,
                  // Pale where states show how much of it: the states fill in.
                  "fill-opacity": [
                    "case",
                    ["boolean", ["feature-state", "been"], false],
                    [
                      "case",
                      ["boolean", ["feature-state", "parts"], false],
                      0.28,
                      0.82,
                    ],
                    ["boolean", ["feature-state", "hover"], false],
                    0.12,
                    0,
                  ],
                },
              },
              {
                id: "state-been",
                type: "fill",
                source: "states",
                paint: {
                  "fill-color": paint.been,
                  "fill-opacity": [
                    "case",
                    ["boolean", ["feature-state", "been"], false],
                    0.82,
                    0,
                  ],
                },
              },
              {
                id: "state-lines",
                type: "line",
                source: "states",
                minzoom: STATES_FROM,
                paint: { "line-color": paint.line, "line-width": 0.7 },
              },
              {
                id: "lines",
                type: "line",
                source: "countries",
                paint: {
                  "line-color": paint.line,
                  "line-width": [
                    "interpolate",
                    ["linear"],
                    ["zoom"],
                    0,
                    0.5,
                    5,
                    1.4,
                  ],
                },
              },
              {
                id: "picked",
                type: "line",
                source: "countries",
                paint: { "line-color": paint.text, "line-width": 2 },
                filter: ["==", ["get", "id"], ""],
              },
              {
                id: "picked-state",
                type: "line",
                source: "states",
                paint: { "line-color": paint.text, "line-width": 2 },
                filter: ["==", ["get", "id"], ""],
              },
              {
                id: "small",
                type: "circle",
                source: "small",
                maxzoom: 5,
                paint: {
                  "circle-radius": 3.5,
                  "circle-color": paint.been,
                  "circle-stroke-color": paint.halo,
                  "circle-stroke-width": 1,
                  "circle-opacity": [
                    "case",
                    ["boolean", ["feature-state", "been"], false],
                    1,
                    0,
                  ],
                  "circle-stroke-opacity": [
                    "case",
                    ["boolean", ["feature-state", "been"], false],
                    1,
                    0,
                  ],
                },
              },
              {
                id: "pins",
                type: "symbol",
                source: "places",
                layout: {
                  "icon-image": "tack",
                  "icon-anchor": "bottom",
                  "icon-allow-overlap": true,
                  "icon-size": [
                    "interpolate",
                    ["linear"],
                    ["zoom"],
                    -1,
                    0.46,
                    1,
                    0.68,
                    3,
                    0.85,
                    6,
                    1.1,
                  ],
                  "text-field": ["step", ["zoom"], "", 3, ["get", "name"]],
                  "text-font": ["Inter", "Helvetica Neue", "Arial"],
                  "text-size": 13,
                  "text-anchor": "top",
                  "text-offset": [0, 0.2],
                  "text-optional": true,
                },
                paint: {
                  "text-color": paint.text,
                  "text-halo-color": paint.halo,
                  "text-halo-width": 1.6,
                },
              },
            ],
          },
        });
        live.touchZoomRotate.disableRotation();
        live.keyboard.disableRotation();
        const ready = live;
        ready.on("load", () => {
          if (gone) return;
          ready.addImage("tack", tack(paint), { pixelRatio: 3 });
          setMap(ready);
        });
        ready.on("click", (event) => {
          const { x, y } = event.point;
          const near = (r: number): [[number, number], [number, number]] => [
            [x - r, y - r],
            [x + r, y + r],
          ];
          const { lng: longitude, lat: latitude } = event.lngLat.wrap();
          const [pin] = ready.queryRenderedFeatures(near(6), {
            layers: ["pins"],
          });
          if (pin)
            return pick.current({ kind: "place", id: pin.properties.id });
          if (ready.getZoom() >= STATES_FROM) {
            const [state] = ready.queryRenderedFeatures(event.point, {
              layers: ["state-been"],
            });
            if (state)
              return pick.current({
                kind: "state",
                id: state.properties.id,
                latitude,
                longitude,
              });
          }
          const [land] = ready.queryRenderedFeatures(event.point, {
            layers: ["land"],
          });
          const [dot] = land
            ? []
            : ready.queryRenderedFeatures(near(10), { layers: ["small"] });
          const id = (land ?? dot)?.properties.id;
          pick.current(
            id && id !== "--"
              ? { kind: "country", id, latitude, longitude }
              : null
          );
        });
        let over: string | null = null;
        const hover = (id: string | null) => {
          if (id === over) return;
          if (over)
            ready.setFeatureState(
              { source: "countries", id: over },
              { hover: false }
            );
          if (id)
            ready.setFeatureState({ source: "countries", id }, { hover: true });
          over = id;
        };
        ready.on("mousemove", "land", (event) => {
          ready.getCanvas().style.cursor = "pointer";
          hover(String(event.features?.[0]?.properties.id ?? "") || null);
        });
        ready.on("mouseleave", "land", () => {
          ready.getCanvas().style.cursor = "";
          hover(null);
        });
      } catch {
        if (!gone) setFailed(true);
      }
    })();
    return () => {
      gone = true;
      live?.remove();
      setMap(null);
    };
  }, [world]);

  useEffect(() => {
    map?.getSource<GeoJSONSource>("places")?.setData(pins(places));
  }, [map, places]);

  useEffect(() => {
    if (!map) return;
    const withParts = new Set([...states].map(countryOf));
    map.removeFeatureState({ source: "countries" });
    map.removeFeatureState({ source: "states" });
    map.removeFeatureState({ source: "small" });
    for (const id of countries) {
      map.setFeatureState(
        { source: "countries", id },
        { been: true, parts: withParts.has(id) }
      );
      map.setFeatureState({ source: "small", id }, { been: true });
    }
    for (const id of states)
      map.setFeatureState({ source: "states", id }, { been: true });
  }, [map, countries, states]);

  useEffect(() => {
    if (!map) return;
    map.setFilter("picked", [
      "==",
      ["get", "id"],
      picked?.kind === "country" ? picked.id : "",
    ]);
    map.setFilter("picked-state", [
      "==",
      ["get", "id"],
      picked?.kind === "state" ? picked.id : "",
    ]);
  }, [map, picked]);

  useEffect(() => {
    if (!map) return;
    map.setPaintProperty("sea", "background-color", look.sea);
    map.setPaintProperty("land", "fill-color", look.land);
    for (const id of ["been", "state-been"])
      map.setPaintProperty(id, "fill-color", look.been);
    for (const id of ["lines", "state-lines"])
      map.setPaintProperty(id, "line-color", look.line);
    for (const id of ["picked", "picked-state"])
      map.setPaintProperty(id, "line-color", look.text);
    map.setPaintProperty("small", "circle-color", look.been);
    map.setPaintProperty("small", "circle-stroke-color", look.halo);
    map.setPaintProperty("pins", "text-color", look.text);
    map.setPaintProperty("pins", "text-halo-color", look.halo);
    map.updateImage("tack", tack(look));
  }, [map, look]);

  const still = () => matchMedia("(prefers-reduced-motion: reduce)").matches;
  useImperativeHandle(ref, () => ({
    goTo: ({ longitude, latitude }) => {
      map?.easeTo({
        center: [longitude, latitude],
        zoom: 4,
        duration: still() ? 0 : 900,
      });
    },
  }));

  const shape = (round: boolean) => {
    if (!map) return;
    setGlobe(round);
    map.setProjection({ type: round ? "globe" : "mercator" });
    map.easeTo({ ...home(round), duration: still() ? 0 : 600 });
  };

  return (
    <div className={cn("relative", className)}>
      <div
        className={cn(
          "relative overflow-hidden rounded-[1.25rem] border",
          boxClassName
        )}
        style={{
          background: globe ? (dark ? "#0a101c" : "#eef3fa") : look.sea,
        }}
      >
        <div
          aria-label={label}
          // Its own stylesheet makes this box relative, so it is sized, not inset.
          className="size-full"
          ref={box}
          role="group"
        />
        {failed ? (
          <p className="absolute inset-0 grid place-items-center p-6 text-center text-muted-foreground text-sm">
            The map couldn't be drawn in this browser.
          </p>
        ) : null}
        <div className="absolute top-3 left-3 flex rounded-full border bg-[var(--glass-float)] p-1 shadow-sm">
          {(
            [
              [false, "Flat", MapIcon],
              [true, "Globe", Globe2],
            ] as const
          ).map(([round, label, Icon]) => (
            <button
              aria-pressed={globe === round}
              className={cn(
                "flex h-9 items-center gap-1.5 rounded-full px-3 font-medium text-sm outline-none focus-visible:ring-2 focus-visible:ring-ring lg:h-7",
                globe === round
                  ? "bg-primary text-primary-foreground"
                  : "text-foreground"
              )}
              key={label}
              onClick={() => shape(round)}
              type="button"
            >
              <Icon aria-hidden className="size-4" />
              {label}
            </button>
          ))}
        </div>
        <div className="absolute top-3 right-3 flex flex-col gap-1.5">
          <Button
            aria-label="Zoom in"
            className="max-lg:size-11"
            onClick={() => map?.zoomIn()}
            size="icon"
            variant="outline"
          >
            <Plus />
          </Button>
          <Button
            aria-label="Zoom out"
            className="max-lg:size-11"
            onClick={() => map?.zoomOut()}
            size="icon"
            variant="outline"
          >
            <Minus />
          </Button>
        </div>
      </div>
      {children}
    </div>
  );
}

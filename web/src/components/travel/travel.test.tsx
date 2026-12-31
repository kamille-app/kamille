import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import {
  act,
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import type { StyleSpecification } from "maplibre-gl";
import type { ReactElement } from "react";
import { toast } from "sonner";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import ProfileTravelMap from "@/components/travel/ProfileTravelMap";
import { TravelPage } from "@/components/travel/TravelPage";
import type { FoundPlace } from "@/lib/travel/client";
import type { Place, SharedTravel, Travel } from "@/lib/travel/model";

/** What the page gave the map library, and what the map would find in a tap. */
type FakeMap = {
  style: StyleSpecification;
  zoom: number;
  under: Record<string, string>;
  pins: string[];
  filled: Map<string, object>;
  click: (event: object) => void;
};
const maps = vi.hoisted(() => [] as FakeMap[]);
vi.mock("@/lib/geo/load-maplibre", () => ({
  loadMapLibre: async () => ({
    Map: class {
      touchZoomRotate = { disableRotation() {} };
      keyboard = { disableRotation() {} };
      me: FakeMap;
      constructor({ style }: { style: StyleSpecification }) {
        this.me = {
          style,
          zoom: 1,
          under: {},
          pins: [],
          filled: new Map(),
          click: () => {},
        };
        maps.push(this.me);
      }
      on(name: string, listener: unknown) {
        if (name === "load") queueMicrotask(listener as () => void);
        if (name === "click") this.me.click = listener as FakeMap["click"];
      }
      getZoom = () => this.me.zoom;
      getSource = () => ({
        setData: (data: { features: { properties: { name: string } }[] }) => {
          this.me.pins = data.features.map((pin) => pin.properties.name);
        },
      });
      queryRenderedFeatures = (_: unknown, { layers }: { layers: string[] }) =>
        layers.flatMap((layer) =>
          this.me.under[layer]
            ? [{ properties: { id: this.me.under[layer] } }]
            : []
        );
      removeFeatureState = ({ source }: { source: string }) => {
        for (const key of this.me.filled.keys()) {
          if (key.startsWith(`${source}:`)) this.me.filled.delete(key);
        }
      };
      setFeatureState = (
        { source, id }: { source: string; id: string },
        state: object
      ) => this.me.filled.set(`${source}:${id}`, state);
      addImage() {}
      updateImage() {}
      setFilter() {}
      setPaintProperty() {}
      setProjection() {}
      easeTo() {}
      remove() {}
    },
  }),
}));
vi.mock("sonner", () => ({
  toast: Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn() }),
}));

const EMPTY: Travel = { visibility: "private", marks: [], places: [] };
const HARBOR: Place = {
  id: "e0000000-0000-4000-8000-000000000001",
  name: "Test Harbor",
  country: "PT",
  region: null,
  latitude: 38.7,
  longitude: -9.1,
  year: 2021,
  month: 5,
};
const FOUND: FoundPlace = {
  name: "Test Falls",
  region: "Vermont, United States",
  latitude: 44.2601,
  longitude: -72.5754,
  country: "US",
  stateGeonamesId: 5242283,
};

let saved: Travel;
let requests: string[];
let refuse: ((path: string) => Response | undefined) | undefined;

/** A server that keeps the map as the real one does. */
async function answer(input: string, init: RequestInit = {}) {
  const method = init.method ?? "GET";
  const path = input.replace("/api/travel", "");
  requests.push(`${method} ${path}`);
  const refused = refuse?.(path);
  if (refused) return refused;
  if (path === "") return Response.json(saved);
  if (path.startsWith("/search")) return Response.json({ places: [FOUND] });
  if (path === "/people/sam") {
    const places = saved.places.map(
      ({ year: _, month: __, ...place }) => place
    );
    return Response.json({ marks: saved.marks, places } satisfies SharedTravel);
  }
  const [, kind, id = ""] = path.split("/");
  const body = init.body ? JSON.parse(String(init.body)) : null;
  if (kind === "sharing") saved = { ...saved, visibility: body.visibility };
  if (kind === "marks") {
    const marks = saved.marks.filter((code) => code !== id);
    saved = { ...saved, marks: method === "PUT" ? [...marks, id] : marks };
  }
  if (kind === "places") {
    const places = saved.places.filter((place) => place.id !== id);
    saved = {
      ...saved,
      places: method === "PUT" ? [...places, { ...body, id }] : places,
    };
  }
  return new Response(null, { status: 204 });
}

beforeEach(() => {
  saved = EMPTY;
  requests = [];
  refuse = undefined;
  maps.length = 0;
  vi.stubGlobal("fetch", vi.fn(answer));
  vi.stubGlobal(
    "ResizeObserver",
    class {
      observe() {}
      unobserve() {}
      disconnect() {}
    }
  );
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  // jsdom has no canvas. The thumbtack is drawn on one.
  vi.spyOn(HTMLCanvasElement.prototype, "getContext").mockReturnValue(
    new Proxy({}, { get: () => () => {}, set: () => true }) as never
  );
});
afterEach(() => {
  cleanup();
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
  vi.clearAllMocks();
});

function show(page: ReactElement) {
  const client = new QueryClient({
    defaultOptions: { queries: { retry: false } },
  });
  render(<QueryClientProvider client={client}>{page}</QueryClientProvider>);
}
async function open(travel: Travel): Promise<FakeMap> {
  saved = travel;
  show(<TravelPage />);
  await waitFor(() => expect(maps).toHaveLength(1));
  await act(async () => {});
  return maps[0]!;
}
function tap(
  map: FakeMap,
  under: FakeMap["under"],
  [lng, lat]: [number, number],
  zoom = 1
) {
  Object.assign(map, { under, zoom });
  act(() =>
    map.click({ point: { x: 9, y: 9 }, lngLat: { wrap: () => ({ lng, lat }) } })
  );
}
const press = (name: string) =>
  fireEvent.click(screen.getByRole("button", { name }));
const seen = (text: string) => screen.findByText(text);

it("adds a place from the search, and its state and country fill in", async () => {
  const map = await open(EMPTY);
  expect(screen.getByText("A map of everywhere you've been")).toBeVisible();
  press("Add your first place");
  fireEvent.change(screen.getByLabelText("Search for a place"), {
    target: { value: "test falls" },
  });
  fireEvent.click(await seen("Test Falls"));
  expect(screen.getByText("Vermont, United States")).toBeVisible();
  press("Add to map");

  await waitFor(() =>
    expect(toast.success).toHaveBeenCalledWith(
      "Test Falls added, and United States is filled in"
    )
  );
  expect(saved.places).toEqual([
    {
      id: expect.stringMatching(/^[0-9a-f-]{36}$/),
      name: "Test Falls",
      country: "US",
      region: "US-VT",
      latitude: 44.2601,
      longitude: -72.5754,
      year: null,
      month: null,
    },
  ]);
  expect(map.pins).toEqual(["Test Falls"]);
  expect(map.filled.get("states:US-VT")).toEqual({ been: true });
  expect(map.filled.get("countries:US")).toEqual({ been: true, parts: true });
  expect(
    screen.getByText("1 of 197 countries · 1 of 50 US states · 1 place")
  ).toBeVisible();
});

it("renames a place, removes it, and brings it back", async () => {
  const map = await open({ ...EMPTY, places: [HARBOR] });
  tap(map, { pins: HARBOR.id }, [-9.1, 38.7]);
  expect(screen.getByText("Portugal · May 2021")).toBeVisible();
  press("Edit");
  fireEvent.change(screen.getByLabelText("Name"), {
    target: { value: " Test Port " },
  });
  press("Save");
  await waitFor(() =>
    expect(saved.places).toEqual([{ ...HARBOR, name: "Test Port" }])
  );

  press("Remove");
  await waitFor(() => expect(saved.places).toEqual([]));
  expect(map.filled.size).toBe(0);
  const [text, options] = vi.mocked(toast).mock.lastCall!;
  expect(text).toBe("Test Port removed");
  const undo = options!.action as { onClick: (event: object) => void };
  act(() => undo.onClick({}));
  await waitFor(() =>
    expect(saved.places).toEqual([{ ...HARBOR, name: "Test Port" }])
  );
  expect(map.pins).toEqual(["Test Port"]);
});

it("fills in a tapped country or state, and clears it", async () => {
  const map = await open(EMPTY);
  tap(map, { land: "PT" }, [-8, 39.6]);
  press("I've been here");
  await waitFor(() => expect(saved.marks).toEqual(["PT"]));
  press("Clear");
  await waitFor(() => expect(saved.marks).toEqual([]));

  // From further out a tap means the country.
  const under = { land: "US", "state-been": "US-OR" };
  tap(map, under, [-121, 44]);
  expect(screen.getByText(/Zoom in to tap states/)).toBeVisible();
  tap(map, under, [-121, 44], 4);
  press("I've been here");
  await waitFor(() => expect(saved.marks).toEqual(["US-OR"]));
  expect(map.filled.get("countries:US")).toEqual({ been: true, parts: true });
});

it("pins a tapped spot to about 10 km", async () => {
  const map = await open(EMPTY);
  tap(map, { land: "US", "state-been": "US-OR" }, [-121.04, 44.06], 4);
  press("Pin this spot");
  fireEvent.change(screen.getByLabelText("Name"), {
    target: { value: "Test Camp" },
  });
  press("Add to map");
  await waitFor(() => expect(saved.places).toHaveLength(1));
  expect(saved.places[0]).toMatchObject({
    name: "Test Camp",
    country: "US",
    region: "US-OR",
    latitude: 44.1,
    longitude: -121,
  });
});

it("ticks countries and states in the list, without the map", async () => {
  await open(EMPTY);
  fireEvent.change(screen.getByLabelText("Find a country"), {
    target: { value: "united" },
  });
  press("United States by state");
  const states = screen.getByRole("list", { name: "states of United States" });
  fireEvent.click(within(states).getByLabelText("Vermont"));
  fireEvent.click(screen.getByLabelText("United Kingdom"));
  await waitFor(() => expect(saved.marks).toEqual(["US-VT", "GB"]));
  // Its state says they have been there.
  expect(screen.getByLabelText("United States")).toBeChecked();
  expect(screen.getByLabelText("United States")).toBeDisabled();
});

it("is only for them until they share it", async () => {
  await open({ ...EMPTY, places: [HARBOR] });
  fireEvent.keyDown(
    screen.getByRole("button", { name: "Who sees your map: Only me" }),
    { key: "Enter" }
  );
  fireEvent.click(
    await screen.findByRole("menuitemradio", { name: /^Friends/ })
  );
  await waitFor(() => expect(saved.visibility).toBe("followers"));
  expect(
    screen.getByRole("button", {
      name: "Who sees your map: Friends",
      hidden: true,
    })
  ).toBeInTheDocument();
});

it("says that a change was not saved and shows what is", async () => {
  await open(EMPTY);
  refuse = (path) =>
    path === "/marks/PT"
      ? Response.json({ error: "Your map is full." }, { status: 409 })
      : undefined;
  fireEvent.click(screen.getByLabelText("Portugal"));
  fireEvent.click(screen.getByLabelText("Spain"));
  await waitFor(() =>
    expect(toast.error).toHaveBeenCalledWith("Your map is full.")
  );
  await waitFor(() =>
    expect(screen.getByLabelText("Portugal")).not.toBeChecked()
  );
  expect(screen.getByLabelText("Spain")).toBeChecked();
  // One change after the other, and one look at the end.
  expect(requests).toEqual(["GET ", "PUT /marks/PT", "PUT /marks/ES", "GET "]);
});

it("says that the map did not load, and tries again", async () => {
  refuse = () => new Response(null, { status: 500 });
  show(<TravelPage />);
  expect(await seen("Couldn't load your travel map.")).toBeVisible();
  expect(screen.queryByText("Where have you been?")).toBeNull();
  refuse = undefined;
  press("Try again");
  expect(await seen("Where have you been?")).toBeVisible();
});

it("shows a friend's map to look at", async () => {
  saved = { visibility: "followers", marks: ["JP"], places: [HARBOR] };
  show(<ProfileTravelMap displayName="Sam" username="sam" />);
  expect(await seen("2 of 197 countries · 1 place")).toBeVisible();
  expect(screen.getByText("Japan, Portugal")).toBeVisible();
  await waitFor(() => expect(maps[0]?.pins).toEqual(["Test Harbor"]));
  tap(maps[0]!, { land: "PT" }, [-8, 39.6]);
  expect(screen.getByText("Test Harbor")).toBeVisible();
  tap(maps[0]!, { land: "ES" }, [-4, 40]);
  expect(screen.queryByText("Test Harbor")).toBeNull();
  for (const name of ["Edit", "Remove", "Pin this spot", "I've been here"]) {
    expect(screen.queryByRole("button", { name })).toBeNull();
  }
});

it("leaves a shared map that is empty off the profile", async () => {
  saved = { ...EMPTY, visibility: "followers" };
  show(<ProfileTravelMap displayName="Sam" username="sam" />);
  expect(screen.getByText("Travel")).toBeVisible();
  await waitFor(() => expect(screen.queryByText("Travel")).toBeNull());
});

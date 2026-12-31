import { areaAt, type Areas } from "./geo";

export type Country = {
  /** ISO 3166-1 code, or "--" for land that no code covers. */
  id: string;
  name: string;
  continent: string;
  /** It fills in, but isn't counted as a country. */
  territory?: true;
  /** Longitude and latitude, for a country too small to see on the map. */
  dot?: [number, number];
};
export type State = {
  /** ISO 3166-2 code, which starts with the country's. */
  id: string;
  name: string;
  /** GeoNames' number, which the place search gives. */
  geonames: number;
};

export type World = {
  countries: Areas<Country>;
  states: Areas<State>;
  countryById: Map<string, Country>;
  stateById: Map<string, State>;
  /** Only for the few countries that Kamille splits into states. */
  statesOf: Map<string, State[]>;
  /** How many countries count, for "14 of 197". */
  total: number;
};

export const countryOf = (state: string) => state.slice(0, 2);

export function makeWorld(
  countries: Areas<Country>,
  states: Areas<State>
): World {
  const allStates = states.features
    .map((area) => area.properties)
    .sort((a, b) => a.name.localeCompare(b.name));
  const statesOf = new Map<string, State[]>();
  for (const state of allStates) {
    const country = countryOf(state.id);
    statesOf.set(country, [...(statesOf.get(country) ?? []), state]);
  }
  const listed = countries.features
    .map((area) => area.properties)
    .filter((country) => country.id !== "--")
    .sort((a, b) => a.name.localeCompare(b.name));
  return {
    countries,
    states,
    countryById: new Map(listed.map((country) => [country.id, country])),
    stateById: new Map(allStates.map((state) => [state.id, state])),
    statesOf,
    total: listed.filter((country) => !country.territory).length,
  };
}

/**
 * About 230 KB and 180 KB compressed, so they load with the map. As text they
 * are parsed faster than as code, and TypeScript doesn't read all of them.
 */
export async function loadWorld(): Promise<World> {
  const [countries, states] = await Promise.all([
    import("./shapes/countries.json?raw"),
    import("./shapes/states.json?raw"),
  ]);
  return makeWorld(JSON.parse(countries.default), JSON.parse(states.default));
}

export type Region = { country: string | null; region: string | null };

/** The country and the state at a position on the map. */
export function regionAt(
  world: World,
  longitude: number,
  latitude: number
): Region {
  const state = areaAt(world.states, longitude, latitude);
  if (state) return { country: countryOf(state.id), region: state.id };
  const country = areaAt(world.countries, longitude, latitude);
  return {
    country: country && country.id !== "--" ? country.id : null,
    region: null,
  };
}

/**
 * The same for a place from the search, which knows its country better than a
 * simplified coastline does.
 */
export function regionOfFound(
  world: World,
  found: {
    country: string | null;
    stateGeonamesId: number | null;
    latitude: number;
    longitude: number;
  }
): Region {
  const here = regionAt(world, found.longitude, found.latitude);
  if (!found.country || !world.countryById.has(found.country)) return here;
  const states = world.statesOf.get(found.country) ?? [];
  const named = states.find(
    (state) => state.geonames === found.stateGeonamesId
  );
  return {
    country: found.country,
    region: named?.id ?? (here.country === found.country ? here.region : null),
  };
}

/** What a country calls the parts it is split into here. */
const PARTS: Record<string, [string, string]> = {
  CA: ["province", "provinces"],
  CN: ["province", "provinces"],
  ID: ["province", "provinces"],
  RU: ["region", "regions"],
  ZA: ["province", "provinces"],
};
export function partName(country: string, count: number): string {
  return (PARTS[country] ?? ["state", "states"])[count === 1 ? 0 : 1]!;
}

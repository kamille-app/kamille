import { countryOf, partName, type World } from "./world";

export type Place = {
  id: string;
  name: string;
  country: string | null;
  region: string | null;
  latitude: number;
  longitude: number;
  /** When, as exact as the person remembers. Both are optional. */
  year: number | null;
  month: number | null;
};
export type Visibility = "private" | "followers";
export type Travel = {
  visibility: Visibility;
  /**
   * Codes of countries and states ticked by hand. A pin fills in its own
   * country and state without one.
   */
  marks: string[];
  places: Place[];
};
/** What a friend gets: where, and not when. */
export type SharedTravel = {
  marks: string[];
  places: Omit<Place, "year" | "month">[];
};

export type Change =
  | { do: "save"; place: Place }
  | { do: "remove"; id: string }
  | { do: "mark"; code: string; on: boolean }
  | { do: "share"; visibility: Visibility };

export function withChange(travel: Travel, change: Change): Travel {
  switch (change.do) {
    case "save":
      return {
        ...travel,
        places: [
          ...travel.places.filter((place) => place.id !== change.place.id),
          change.place,
        ],
      };
    case "remove":
      return {
        ...travel,
        places: travel.places.filter((place) => place.id !== change.id),
      };
    case "mark": {
      const others = travel.marks.filter((code) => code !== change.code);
      return {
        ...travel,
        marks: change.on ? [...others, change.code] : others,
      };
    }
    case "share":
      return { ...travel, visibility: change.visibility };
  }
}

export type Visited = { countries: Set<string>; states: Set<string> };

export function visited({ marks, places }: SharedTravel): Visited {
  const states = new Set([
    ...marks.filter((code) => code.includes("-")),
    ...places.flatMap((place) => place.region ?? []),
  ]);
  const countries = new Set([
    ...marks.filter((code) => !code.includes("-")),
    ...places.flatMap((place) => place.country ?? []),
    ...[...states].map(countryOf),
  ]);
  return { countries, states };
}

/** Washington, D.C. fills in, but it isn't one of the 50 states. */
const NOT_COUNTED = new Set(["US-DC"]);

export function stateTally(world: World, states: Set<string>, country: string) {
  const all = (world.statesOf.get(country) ?? []).filter(
    (state) => !NOT_COUNTED.has(state.id)
  );
  return {
    been: all.filter((state) => states.has(state.id)).length,
    of: all.length,
  };
}

export const count = (n: number, one: string, many: string) =>
  `${n} ${n === 1 ? one : many}`;

/** "15 of 197 countries · 8 of 50 US states · 20 places", or null for none. */
export function summary(world: World, travel: SharedTravel): string | null {
  const been = visited(travel);
  const countries = [...been.countries].flatMap(
    (id) => world.countryById.get(id) ?? []
  );
  const territories = countries.filter((country) => country.territory).length;
  const us = stateTally(world, been.states, "US");
  const parts = [
    countries.length > 0 &&
      `${countries.length - territories} of ${world.total} countries`,
    territories > 0 && count(territories, "territory", "territories"),
    us.been > 0 && `${us.been} of ${us.of} US ${partName("US", us.of)}`,
    travel.places.length > 0 && count(travel.places.length, "place", "places"),
  ].filter(Boolean);
  return parts.length > 0 ? parts.join(" · ") : null;
}

export const MONTHS = Array.from({ length: 12 }, (_, month) =>
  new Date(Date.UTC(2024, month, 1)).toLocaleDateString("en-US", {
    month: "long",
    timeZone: "UTC",
  })
);

export function when({
  year,
  month,
}: Pick<Place, "year" | "month">): string | null {
  if (!year) return null;
  return month ? `${MONTHS[month - 1]!.slice(0, 3)} ${year}` : String(year);
}

/** "Vermont, United States", or "" at sea. */
export function regionLabel(
  world: World,
  place: Pick<Place, "country" | "region">
): string {
  return [
    place.region && world.stateById.get(place.region)?.name,
    place.country && world.countryById.get(place.country)?.name,
  ]
    .filter(Boolean)
    .join(", ");
}

/** Text without accents or case, so "sao" finds São Tomé. */
export function plain(text: string): string {
  return text.normalize("NFD").replace(/\p{M}/gu, "").toLowerCase().trim();
}

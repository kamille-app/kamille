// @vitest-environment node
import { beforeAll, expect, it } from "vitest";
import { stateTally, summary, visited } from "./model";
import { loadWorld, regionAt, regionOfFound, type World } from "./world";

let world: World;
beforeAll(async () => {
  world = await loadWorld();
});

it("has each country and state once, inside the country it names", () => {
  expect(world.total).toBe(197);
  expect(world.countryById.size).toBe(248);
  // The one more has no code, and never fills in.
  expect(world.countries.features).toHaveLength(249);
  expect(world.states.features).toHaveLength(world.stateById.size);
  expect(
    Object.fromEntries(
      [...world.statesOf].map(([country, states]) => [country, states.length])
    )
  ).toEqual({
    AU: 8,
    BR: 27,
    CA: 13,
    CN: 31,
    ID: 33,
    IN: 36,
    RU: 83,
    US: 51,
    ZA: 9,
  });
  for (const country of world.countryById.values()) {
    expect(country.name, country.id).not.toBe("");
    expect(country.id).toMatch(/^[A-Z]{2}$/);
  }
  for (const id of world.stateById.keys()) {
    // What the server takes for a code.
    expect(id).toMatch(/^[A-Z]{2}-[A-Z0-9]{1,3}$/);
  }
});

it("goes by the ISO codes where land is disputed", () => {
  for (const [place, longitude, latitude, country] of [
    ["Crimea", 34.1, 45, "UA"],
    ["Somaliland", 45, 9.6, "SO"],
    ["Northern Cyprus", 33.6, 35.3, "CY"],
    ["Siachen Glacier", 77.1, 35.4, null],
  ] as const) {
    expect(regionAt(world, longitude, latitude), place).toEqual({
      country,
      region: null,
    });
  }
});

it("finds what is under a tap", () => {
  expect(regionAt(world, -72.6, 44.3)).toEqual({
    country: "US",
    region: "US-VT",
  });
  expect(regionAt(world, 2, 46.5)).toEqual({ country: "FR", region: null });
  expect(regionAt(world, -40, 35)).toEqual({ country: null, region: null });
});

it("takes the country and state that the search names over the drawn coast", () => {
  const found = { country: "US", stateGeonamesId: 5242283 };
  // At sea, as a pier can be on a simplified map.
  const sea = { latitude: 35, longitude: -40 };
  expect(regionOfFound(world, { ...found, ...sea })).toEqual({
    country: "US",
    region: "US-VT",
  });
  expect(
    regionOfFound(world, { country: "GI", stateGeonamesId: null, ...sea })
  ).toEqual({ country: "GI", region: null });
  // Without a number for the state, the position gives it.
  const inside = { latitude: 44.3, longitude: -72.6 };
  expect(
    regionOfFound(world, { ...found, stateGeonamesId: null, ...inside }).region
  ).toBe("US-VT");
  // The state of another country is not taken.
  expect(
    regionOfFound(world, { country: "CA", stateGeonamesId: null, ...inside })
  ).toEqual({ country: "CA", region: null });
});

it("counts territories and Washington, D.C. apart", () => {
  const travel = { marks: ["PT", "PR", "US-DC", "US-VT", "CA-ON"], places: [] };
  expect(summary(world, travel)).toBe(
    "3 of 197 countries · 1 territory · 1 of 50 US states"
  );
  expect(stateTally(world, visited(travel).states, "CA")).toEqual({
    been: 1,
    of: 13,
  });
  expect(summary(world, { marks: [], places: [] })).toBeNull();
});

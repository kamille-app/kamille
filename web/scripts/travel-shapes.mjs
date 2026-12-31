// Makes the shapes of the travel map from Natural Earth, which is in the
// public domain. The results are committed, so nobody needs to run this to
// build Kamille. From web/, with Node 22 or later:
//   npx --yes --package mapshaper@0.8.40 -- node scripts/travel-shapes.mjs
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const VERSION = "v5.1.2";
const SOURCE = `https://raw.githubusercontent.com/nvkelso/natural-earth-vector/${VERSION}/geojson`;
const OUT = resolve(import.meta.dirname, "../src/lib/travel/shapes");

/** Not members or observers of the United Nations, or uninhabited. Kosovo and
 * Taiwan are neither, and Kamille counts them as countries. */
const TERRITORIES = new Set(
  (
    "AI AQ AS AW AX BL BM BQ CC CK CW CX EH FK FO GF GG GI GL GP GS GU HK HM " +
    "IM IO JE KY MF MO MP MQ MS NC NF NU PF PM PN PR RE SH SJ SX TC TF TK VG " +
    "VI WF YT"
  ).split(" ")
);
/** Too small for this scale of Natural Earth. It has a dot on the map. */
const DOTS = [["GI", "Europe", 36.14, -5.35]];
/** What people call them, where the standard name is longer or different. */
const NAMES = {
  CD: "DR Congo",
  CG: "Republic of the Congo",
  HK: "Hong Kong",
  MM: "Myanmar",
  MO: "Macao",
  PS: "Palestine",
};
const standard = new Intl.DisplayNames(["en"], { type: "region" });
const nameOf = (id) => NAMES[id] ?? standard.of(id);

async function load(name) {
  const answer = await fetch(`${SOURCE}/${name}.geojson`);
  if (!answer.ok) throw new Error(`${name}: ${answer.status}`);
  return answer.json();
}
const [units, provinces] = await Promise.all([
  load("ne_50m_admin_0_map_units"),
  load("ne_50m_admin_1_states_provinces"),
]);

// Natural Earth draws who controls the land. Kamille goes by the ISO 3166
// codes, as its place search does, so that a pin and the country under it
// agree: Crimea is in Ukraine, Somaliland in Somalia and Northern Cyprus in
// Cyprus. The Siachen Glacier has no code, and never fills in.
const CODES = { SOL: "SO", CYN: "CY", KAS: "--" };
const isCrimea = (feature) => /^UA-4[03]$/.test(feature.properties.iso_3166_2);
const countries = {
  type: "FeatureCollection",
  features: units.features.map(({ geometry, properties: p }) => ({
    type: "Feature",
    properties: {
      id: CODES[p.GU_A3] ?? p.ISO_A2_EH,
      continent: p.CONTINENT.startsWith("Seven seas") ? "Islands" : p.CONTINENT,
      x: p.LABEL_X,
      y: p.LABEL_Y,
    },
    geometry,
  })),
};
const crimea = {
  type: "FeatureCollection",
  features: provinces.features.filter(isCrimea),
};
const states = {
  type: "FeatureCollection",
  features: provinces.features
    .filter((feature) => !isCrimea(feature))
    .map(({ geometry, properties: p }) => {
      // Jervis Bay has no code of its own. The capital's courts serve it.
      const jervis = p.iso_3166_2.startsWith("AU-X02");
      return {
        type: "Feature",
        properties: {
          id: jervis ? "AU-ACT" : p.iso_3166_2,
          name: jervis ? null : p.name_en || p.name,
          geonames: jervis ? null : p.gn_id,
        },
        geometry,
      };
    }),
};

const folder = mkdtempSync(join(tmpdir(), "travel-shapes-"));
const file = (name) => join(folder, `${name}.json`);
try {
  writeFileSync(file("countries"), JSON.stringify(countries));
  writeFileSync(file("crimea"), JSON.stringify(crimea));
  writeFileSync(file("states"), JSON.stringify(states));
  const mapshaper = (...args) =>
    execFileSync("mapshaper", args, { stdio: ["ignore", "ignore", "inherit"] });
  mapshaper(
    ...["-i", file("countries"), "name=countries"],
    ...["-i", file("crimea"), "name=crimea"],
    ...["-dissolve", "target=crimea"],
    ...["-erase", "crimea", "target=countries"],
    ...["-each", 'id="UA"', "target=crimea"],
    ...["-merge-layers", "target=countries,crimea", "force", "name=countries"],
    ...["-dissolve", "id", "copy-fields=continent,x,y", "target=countries"],
    ...["-o", file("joined"), "target=countries"]
  );
  // Simplified together, so that a state's border stays on its country's.
  mapshaper(
    ...["-i", file("joined"), file("states"), "combine-files", "snap"],
    ...["-dissolve", "id", "copy-fields=name,geonames", "target=states"],
    ...["-simplify", "weighted", "keep-shapes", "50%", "target=*"],
    ...["-each", "km2=Math.round(this.area/1e6)", "target=joined"],
    ...["-o", folder, "force", "format=geojson", "precision=0.01", "target=*"]
  );
  const read = (name) => JSON.parse(readFileSync(file(name), "utf8")).features;
  const byId = (a, b) => (a.properties.id < b.properties.id ? -1 : 1);
  const round = (n) => Math.round(n * 100) / 100;
  const world = [
    ...read("joined").map(({ geometry, properties: p }) => ({
      type: "Feature",
      properties: {
        id: p.id,
        name: p.id === "--" ? "" : nameOf(p.id),
        continent: p.continent,
        ...(TERRITORIES.has(p.id) ? { territory: true } : {}),
        // Easy to miss on the map of the world, so it has a dot too.
        ...(p.km2 < 6000 && p.id !== "--"
          ? { dot: [round(p.x), round(p.y)] }
          : {}),
      },
      geometry,
    })),
    ...DOTS.map(([id, continent, lat, lon]) => ({
      type: "Feature",
      properties: {
        id,
        name: nameOf(id),
        continent,
        territory: true,
        dot: [lon, lat],
      },
      geometry: null,
    })),
  ].sort(byId);
  const parts = read("states").sort(byId);
  const save = (name, features) =>
    writeFileSync(
      join(OUT, `${name}.json`),
      `{"type":"FeatureCollection","features":[\n${features
        .map((feature) => JSON.stringify(feature))
        .join(",\n")}\n]}\n`
    );
  save("countries", world);
  save("states", parts);
  const counted = world.filter(
    ({ properties: p }) => p.id !== "--" && !p.territory
  );
  console.log(
    `${counted.length} countries, ${world.length - counted.length - 1} territories, ${parts.length} states`
  );
} finally {
  rmSync(folder, { recursive: true, force: true });
}

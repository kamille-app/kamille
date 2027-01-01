// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

/** `/admin` as a part of an address, in any text of the code. */
const ADDRESS = /["'`][^"'`\s]*\/admin(?![\w-])/;

it("excludes operator endpoints from the public app", () => {
  const pages = globSync("src/routes/**/*.{ts,tsx}");
  expect(pages.length).toBeGreaterThan(0);
  expect(pages.filter((file) => /[/.]admin/i.test(file))).toEqual([]);
  const inventory: Record<string, Record<string, number>> = JSON.parse(
    readFileSync("../api/routes.json", "utf8")
  );
  const routes = Object.values(inventory).flatMap(Object.keys);
  expect(routes.length).toBeGreaterThan(0);
  expect(routes.filter((route) => /\/admin(?![\w-])/.test(route))).toEqual([]);
  const sources = globSync("../api/{server,crates/*}/src/**/*.rs");
  expect(sources.length).toBeGreaterThan(0);
  expect(
    sources.filter((file) => ADDRESS.test(readFileSync(file, "utf8")))
  ).toEqual([]);
});

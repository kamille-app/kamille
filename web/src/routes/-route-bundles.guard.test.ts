// @vitest-environment node
/**
 * Keeps page code out of the JavaScript that every page downloads. The
 * router puts each page's component in its own file, but only when the route
 * file does not export that component, and `validateSearch` and `params` are
 * always in the shared part.
 *
 * It reads the source, so it knows a component by its name: a capital first
 * and a small letter somewhere. It follows imports only from the root and the
 * landing page. Page code that a loader imports still reaches every page, and
 * only the size of a build shows that: `scripts/spa/smoke.ts` has the limits.
 */
import { existsSync, globSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { expect, it } from "vitest";

const files = globSync("src/routes/**/*.{ts,tsx}").filter(
  (file) => !/\.test\.tsx?$/.test(file)
);
/** `export function Page`, `export default Page` and `export { a, Page }`. */
function exportedComponents(source: string): string[] {
  const declared = source.matchAll(
    /^export (?:default )?(?:async )?(?:function|const|let|class) (\w+)/gm
  );
  const named = source.matchAll(/^export default (\w+);/gm);
  const listed = [...source.matchAll(/^export \{([^}]*)\}/gm)].flatMap(
    ([, list = ""]) =>
      list
        .split(",")
        .map((item) => item.trim())
        .filter((item) => !item.startsWith("type "))
        .flatMap((item) => item.split(/\s+as\s+/))
  );
  return [
    ...new Set([
      ...[...declared, ...named].map(([, name]) => name!),
      ...listed,
    ]),
  ].filter((name) => /^[A-Z]\w*[a-z]/.test(name) && name !== "Route");
}

it("knows an exported component in each way to write it", () => {
  const cases: [string, string[]][] = [
    ["export function Page() {}", ["Page"]],
    ["export default async function Page() {}", ["Page"]],
    ["export const QRPage = () => null;", ["QRPage"]],
    ["export class Page {}", ["Page"]],
    ["function Page() {}\nexport default Page;", ["Page"]],
    ["export { Page };", ["Page"]],
    ["export {\n  helper,\n  Page,\n  type Props,\n};", ["Page"]],
    ["export { Page as page };", ["Page"]],
    ['export { Page } from "./page";', ["Page"]],
    ["export const Route = createFileRoute()", []],
    ["export { Route };\nexport const PAGE_SIZE = 20;", []],
    ["export function returnPath() {}\nexport type Props = {};", []],
  ];
  for (const [source, names] of cases) {
    expect(exportedComponents(source), source).toEqual(names);
  }
});

it("exports no component from a route file", () => {
  const exported = files
    .filter((file) => file.endsWith(".tsx"))
    .flatMap((file) =>
      exportedComponents(readFileSync(file, "utf8")).map(
        (name) => `${file}: move ${name} to src/components`
      )
    );
  expect(exported).toEqual([]);
});

it("loads no validation library to read an address", () => {
  const heavy = files.filter((file) => {
    const source = readFileSync(file, "utf8");
    return /from "(?:arktype|@\/lib\/validation|@\/lib\/training-week\/input)"/.test(
      source
    );
  });
  expect(heavy).toEqual([]);
});

/** What a file imports as it loads, without types and `import()`. */
function importsOf(source: string): string[] {
  return [
    ...source.matchAll(
      /^(?:import|export)\s+(?!type\b)(?:[\w*{][^;]*?\sfrom\s+)?"([^"]+)"/gm
    ),
  ].map(([, name]) => name!);
}

/** What a file imports later, with `import()`. */
const laterImportsOf = (source: string) =>
  [...source.matchAll(/\bimport\(\s*"([^"]+)"/g)].map(([, name]) => name!);

/** The packages behind some files, each with the way that leads to it. */
function packagesBehind(entries: string[], later = false) {
  const packages = new Map<string, string>();
  const seen = new Map(entries.map((file) => [file, file]));
  for (const [file, way] of seen) {
    const source = readFileSync(file, "utf8");
    for (const name of [
      ...importsOf(source),
      ...(later ? laterImportsOf(source) : []),
    ]) {
      if (!/^(?:@\/|\.)/.test(name)) {
        if (!packages.has(name)) packages.set(name, way);
        continue;
      }
      const base = name.startsWith("@/")
        ? join("src", name.slice(2))
        : join(dirname(file), name);
      const found = ["", ".ts", ".tsx", "/index.ts", "/index.tsx"]
        .map((end) => base + end)
        .find((path) => /\.tsx?$/.test(path) && existsSync(path));
      if (found && !seen.has(found)) seen.set(found, `${way} > ${found}`);
    }
  }
  return packages;
}

it("follows imports, but not types or what loads later", () => {
  const source = `import "a";
import type { B } from "b";
import { c, type C } from "c";
import {
  d,
} from "d";
export { e } from "e";
export type { F } from "f";
const g = () => import("g");
`;
  expect(importsOf(source)).toEqual(["a", "c", "d", "e"]);
});

it("keeps what a first visit does not need out of the landing page", () => {
  const packages = packagesBehind([
    "src/router.tsx",
    "src/routes/__root.tsx",
    "src/routes/index.tsx",
  ]);
  // The way through the files works at all.
  expect([...packages.keys()]).toContain("@radix-ui/react-slot");
  const late =
    /^(?:arktype|cmdk|motion|sonner|date-fns|react-markdown|maplibre-gl|@tanstack\/charts|@dnd-kit|@radix-ui\/react-(?!slot$))/;
  expect([...packages].filter(([name]) => late.test(name))).toEqual([]);
});

it("sends the validation library to no page", () => {
  const packages = packagesBehind(["src/router.tsx", ...files], true);
  // The map loads only later, and only on some pages.
  expect([...packages.keys()]).toContain("maplibre-gl");
  // `@/lib/http/shape` has small checks for what the API answers.
  expect(packages.get("arktype")).toBeUndefined();
});

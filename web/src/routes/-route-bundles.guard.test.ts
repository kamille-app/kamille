// @vitest-environment node
/**
 * Keeps page code out of the JavaScript that every page downloads. The
 * router puts each page's component in its own file, but only when the route
 * file does not export that component, and `validateSearch` and `params` are
 * always in the shared part.
 *
 * It reads the source, so it knows a component by its name: a capital first
 * and a small letter somewhere. It does not follow imports. Page code that the
 * root, the app shell or a loader imports still reaches every page, and only
 * the size of a build shows that.
 */
import { globSync, readFileSync } from "node:fs";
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

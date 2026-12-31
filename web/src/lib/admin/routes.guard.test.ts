// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

it("excludes operator endpoints from the public app", () => {
  expect(globSync("src/routes/dashboard/admin*.tsx")).toEqual([]);
  const inventory: Record<string, Record<string, number>> = JSON.parse(
    readFileSync("../api/routes.json", "utf8")
  );
  expect(
    Object.values(inventory)
      .flatMap(Object.keys)
      .filter((route) => route.includes("/admin/"))
  ).toEqual([]);
  expect(globSync("../api/server/src/public/admin{.rs,/**}")).toEqual([]);
});

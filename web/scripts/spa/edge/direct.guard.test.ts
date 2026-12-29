// @vitest-environment node
import { globSync } from "node:fs";
import { expect, it } from "vitest";
import { directPage } from "./handler";
import { publicTypes } from "./public-files";

it("serves every production page on a direct document load", () => {
  const missing: string[] = [];
  for (const file of globSync("src/routes/**/*.tsx")) {
    if (/\/preview\/|\.test\.tsx$|\/__root\.tsx$/.test(file)) continue;
    const route = file
      .slice("src/routes".length)
      .replace(/(?:index)?\.tsx$/, "");
    const path = route.replace(
      /\$\w+/g,
      "11111111-1111-4111-8111-111111111111"
    );
    if (!directPage(path)) missing.push(route);
  }
  expect(missing).toEqual([]);
});

it("can pin every public SPA asset", () => {
  for (const path of globSync("public/**/*.*")) {
    expect(publicTypes(path.slice("public".length)), path).toBeDefined();
  }
  for (const path of [
    "/api/user.json",
    "/.well-known/oauth.json",
    "/landing/../api.json",
    "/index.html",
    "/assets/x.js",
  ]) {
    expect(publicTypes(path), path).toBeUndefined();
  }
});

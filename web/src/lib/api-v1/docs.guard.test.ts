import { readFileSync } from "node:fs";
import { describe, expect, it } from "vitest";
import { aboutForOrigin } from "@/lib/api-v1/about";
import { LEGAL_LAST_UPDATED } from "@/lib/legal";
import { API_DOCS, docExamples } from "@/test/api-docs";

/**
 * The app's repository takes the examples out of the contract by their names,
 * so a new one needs a name and an old name must stay.
 */
describe.each(API_DOCS)("the examples in %s", (file) => {
  const examples = docExamples(file);

  it("all have a name of their own", () => {
    const blocks = readFileSync(file, "utf8").match(/^\s*```json/gm) ?? [];
    expect(examples).toHaveLength(blocks.length);
    expect(examples.filter(({ name }) => name === null)).toEqual([]);
    const names = examples.map(({ name }) => name);
    expect(
      names.filter((name) => !/^[a-z0-9]+(-[a-z0-9]+)*$/.test(name!))
    ).toEqual([]);
    expect(new Set(names).size).toBe(names.length);
  });

  it("are JSON", () => {
    for (const { name, text } of examples) {
      expect(() => JSON.parse(text), `${name}`).not.toThrow();
    }
  });
});

it("the about example has the date of the legal pages", () => {
  const about = docExamples("../docs/api-v1/settings.md").find(
    ({ name }) => name === "about"
  );
  // After changing the date in `src/lib/legal.ts`, change the example too.
  expect(JSON.parse(about!.text).legalUpdatedOn).toBe(LEGAL_LAST_UPDATED);
});

it("keeps the Rust about manifest in sync with the mobile presenter", () => {
  const manifest = JSON.parse(readFileSync("../api/server/src/about.json", "utf8"));
  expect(manifest, "Run bun --no-env-file ../api/generate-about.ts").toEqual(
    aboutForOrigin("")
  );
});

it("only shows hosted support for the hosted site", () => {
  expect(aboutForOrigin("https://kamille.app").contactEmail).toBe(
    "privacy@kamille.app"
  );
  for (const origin of [
    "",
    "https://kamille.app.example.org",
    "http://localhost:8080",
  ]) {
    expect(aboutForOrigin(origin).contactEmail).toBeNull();
  }
});

// @vitest-environment node
import { globSync, readFileSync } from "node:fs";
import { expect, it } from "vitest";

/**
 * A guard test reads the source and fails when a file breaks a rule, such as
 * "nothing but these files may read that table". Whoever breaks one is
 * working somewhere else, so CI has to run them. It runs the files named
 * `*.guard.test.ts` (`bun run test:guards`), without a database or any other
 * service.
 */
const ELSEWHERE = [
  // Part of `bun run validate`, which CI runs too.
  "src/components/ui/radix-layers.test.ts",
];

/** Setting an address nobody connects to is not using a database. */
const PLACEHOLDER = /process\.env\.DATABASE_URL \?\?=/g;

it("CI runs every test that walks the source and needs no database", () => {
  const missing = globSync(["src/**/*.test.{ts,tsx}", "scripts/**/*.test.ts"])
    .filter((path) => !/\.guard\.test\.tsx?$/.test(path))
    .filter((path) => !ELSEWHERE.includes(path))
    .filter((path) => {
      const source = readFileSync(path, "utf8").replace(PLACEHOLDER, "");
      return (
        /\b(readdirSync|globSync)\(/.test(source) &&
        !/DATABASE_URL|testSql\(/.test(source)
      );
    });
  expect(missing).toEqual([]);
});

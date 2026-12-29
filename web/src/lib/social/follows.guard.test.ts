// @vitest-environment node
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join, relative } from "node:path";
import { describe, expect, it } from "vitest";

describe("who reads follows", () => {
  it("is only the friends module and the friend actions", () => {
    const root = join(process.cwd(), "src");
    const allowed = new Set([
      "lib/social/friends.ts",
      "lib/social/friend-actions.ts",
      "lib/db/schema.activities.ts",
      "lib/db/relations.ts",
    ]);
    const offenders: string[] = [];
    const walk = (dir: string) => {
      for (const name of readdirSync(dir)) {
        const path = join(dir, name);
        if (statSync(path).isDirectory()) {
          walk(path);
          continue;
        }
        if (!/\.(ts|tsx)$/.test(name) || /\.test\.tsx?$/.test(name)) {
          continue;
        }
        const file = relative(root, path);
        if (allowed.has(file)) {
          continue;
        }
        const source = readFileSync(path, "utf8");
        const importsTable =
          /import\s*{[^}]*\bfollows\b[^}]*}\s*from\s*["']@\/lib\/db\/schema\.activities["']/.test(
            source
          );
        const rawSql = /\b(from|join)\s+"?follows"?\b/i.test(source);
        if (importsTable || rawSql) {
          offenders.push(file);
        }
      }
    };
    walk(root);
    expect(offenders).toEqual([]);
  });
});

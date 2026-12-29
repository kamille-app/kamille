/**
 * The settings page bundles this form for the browser. If its imports ever
 * reach server code (the database, the code store, mail rendering), the built
 * page fails to load. Walk the form's own imports and check.
 */
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { expect, it } from "vitest";

const SRC = resolve(__dirname, "../..");
const ENTRY = join(SRC, "components/settings/ChangeEmailForm.tsx");

const SERVER_PACKAGES = [
  /^drizzle-orm/,
  /^postgres$/,
  /^node:/,
  /^better-auth\/api/,
];
const SERVER_FILES = [
  "lib/db/",
  "lib/auth/email-code.ts",
  "lib/auth/change-email.ts",
  "lib/auth/change-email-code.ts",
  "lib/auth/auth.server.ts",
  "lib/email/",
];

function resolveLocal(from: string, spec: string): string | null {
  let base: string;
  if (spec.startsWith("@/")) base = join(SRC, spec.slice(2));
  else if (spec.startsWith(".")) base = resolve(dirname(from), spec);
  else return null;
  for (const ext of ["", ".ts", ".tsx", "/index.ts", "/index.tsx"]) {
    const file = base + ext;
    if (existsSync(file) && /\.tsx?$/.test(file)) return file;
  }
  return null;
}

function importsOf(file: string): string[] {
  const source = readFileSync(file, "utf8");
  const specs: string[] = [];
  const pattern = /^\s*(import|export)\s+(?!type\b)[^;]*?from\s+"([^"]+)"/gms;
  for (const match of source.matchAll(pattern)) specs.push(match[2]);
  return specs;
}

it("keeps the change email form free of server imports", () => {
  const seen = new Set<string>();
  const problems: string[] = [];
  const queue = [ENTRY];
  while (queue.length > 0) {
    const file = queue.pop()!;
    if (seen.has(file)) continue;
    seen.add(file);
    const relative = file.slice(SRC.length + 1);
    if (SERVER_FILES.some((prefix) => relative.startsWith(prefix))) {
      problems.push(relative);
      continue;
    }
    for (const spec of importsOf(file)) {
      if (SERVER_PACKAGES.some((pattern) => pattern.test(spec))) {
        problems.push(`${relative} -> ${spec}`);
        continue;
      }
      const next = resolveLocal(file, spec);
      if (next) queue.push(next);
    }
  }
  expect(seen.size).toBeGreaterThan(3);
  expect(problems).toEqual([]);
});

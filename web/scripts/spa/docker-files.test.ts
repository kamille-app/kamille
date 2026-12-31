// @vitest-environment node
/**
 * The images build from the files that `.dockerignore` lets through. A script
 * it leaves out fails only in the image, and every other build still works.
 */
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, normalize } from "node:path";
import { expect, it } from "vitest";

const read = (file: string) => readFileSync(file, "utf8");

/** Docker's rules for the patterns in use here: the last one that fits wins. */
function ignores(rules: string, file: string): boolean {
  let ignored = false;
  for (const line of rules.split("\n").map((rule) => rule.trim())) {
    if (!line || line.startsWith("#")) continue;
    const allows = line.startsWith("!");
    const pattern = line
      .replace(/^!/, "")
      .replace(/\/$/, "")
      .replace(/[.+^${}()|[\]\\]/g, "\\$&")
      .replace(/\*\*\/|\*\*|\*|\?/g, (part) =>
        part === "**/"
          ? "(?:.*/)?"
          : part === "**"
            ? ".*"
            : "[^/]" + (part === "*" ? "*" : "")
      );
    if (new RegExp(`^${pattern}(?:/.*)?$`).test(file)) ignored = !allows;
  }
  return ignored;
}

/** The files behind some scripts, through relative imports and `@/`. */
function filesBehind(entries: string[]): string[] {
  const seen = new Set(entries);
  for (const file of seen) {
    if (!/\.tsx?$/.test(file)) continue;
    for (const [, name] of read(file).matchAll(
      /\b(?:from|import)\s*\(?\s*"((?:\.|@\/)[^"]+)"/g
    )) {
      const base = name!.startsWith("@/")
        ? join("src", name!.slice(2))
        : normalize(join(dirname(file), name!));
      const found = ["", ".ts", ".tsx", "/index.ts", "/index.tsx"]
        .map((end) => base + end)
        .find((path) => /\.\w+$/.test(path) && existsSync(path));
      expect(found, `${file} imports ${name}`).toBeDefined();
      seen.add(found!);
    }
  }
  return [...seen];
}

const rules = read(".dockerignore");

it("reads the patterns of .dockerignore", () => {
  expect(ignores(rules, "scripts/spa/build.ts")).toBe(false);
  expect(ignores(rules, "src/lib/utils.ts")).toBe(false);
  expect(ignores(rules, "scripts/spa/smoke.ts")).toBe(true);
  expect(ignores(rules, "smoke/run.ts")).toBe(true);
  expect(ignores(rules, "src/.env.local")).toBe(true);
  expect(ignores(rules, "src/node_modules/a/b.js")).toBe(true);
});

it.each(["Dockerfile", "Dockerfile.site"])(
  "lets through every file that %s builds from",
  (name) => {
    const steps = read(name).replace(/\\\n/g, " ");
    const copied = [...steps.matchAll(/^COPY (?!--from)(.+) \S+$/gm)].flatMap(
      ([, sources]) => sources!.split(" ")
    );
    const { scripts } = JSON.parse(read("package.json"));
    const commands = [...steps.matchAll(/^RUN (.+)$/gm)]
      .map(([, command]) => command!)
      .map((command) =>
        command.replace(/bun run ([\w:]+)/g, (_, script) => scripts[script])
      )
      .join(" ");
    const entries = [
      ...new Set(commands.match(/scripts\/[\w./-]+\.ts/g) ?? []),
    ];
    expect(entries).toContain("scripts/spa/build.ts");
    const needed = filesBehind([
      ...entries,
      ...copied.filter((path) => /\.\w+$/.test(path)),
    ]);
    // `COPY scripts/spa` does not fail for a file that is not let through.
    expect(needed).toContain("scripts/spa/headers.ts");
    expect(needed.filter((file) => ignores(rules, file))).toEqual([]);
    const places = [...copied, "package.json"];
    expect(
      needed.filter(
        (file) =>
          !places.some(
            (place) => file === place || file.startsWith(place + "/")
          )
      ),
      "needed, but copied by no step"
    ).toEqual([]);
  }
);

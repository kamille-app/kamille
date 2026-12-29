/**
 * The JSON examples in the contract of `/api/v1`, by the name in the comment
 * before each: `<!-- example: name -->`.
 */
import { readFileSync, writeFileSync } from "node:fs";
import { expect } from "vitest";

/** The files where every example has a name. Add a new one here. */
export const API_DOCS = [
  "../docs/api-v1.md",
  "../docs/api-v1/apple-health.md",
  "../docs/api-v1/connections.md",
  "../docs/api-v1/fitness.md",
  "../docs/api-v1/health.md",
  "../docs/api-v1/media.md",
  "../docs/api-v1/music.md",
  "../docs/api-v1/nutrition.md",
  "../docs/api-v1/push.md",
  "../docs/api-v1/settings.md",
  "../docs/api-v1/social.md",
  "../docs/api-v1/tasks.md",
  "../docs/api-v1/ai-apps.md",
];

export type DocExample = { line: number; name: string | null; text: string };

/** Every JSON block of a file, also one without a name. */
export function docExamples(file: string): DocExample[] {
  const doc = readFileSync(file, "utf8");
  return [
    ...doc.matchAll(
      /^(?:<!-- example: (.+?) -->\n\s*)?```jsonc?\n([^]*?)^```$/gm
    ),
  ].map((match) => ({
    line: doc.slice(0, match.index).split("\n").length,
    name: match[1] ?? null,
    text: match[2]!,
  }));
}

export function docExample(file: string, name: string): any {
  const found = docExamples(file).find((example) => example.name === name);
  if (!found) {
    throw new Error(`${file} has no example named ${name}`);
  }
  return JSON.parse(found.text);
}

/**
 * Checks an example against a real answer. `UPDATE_API_DOCS=1` rewrites it;
 * run `bun fmt` after that.
 */
export function checkDocExample(file: string, name: string, answer: unknown) {
  if (process.env.UPDATE_API_DOCS) {
    writeFileSync(
      file,
      readFileSync(file, "utf8").replace(
        new RegExp(`(<!-- example: ${name} -->\\s*\`\`\`json\\n)[^]*?(\`\`\`)`),
        (_all, start, end) =>
          `${start}${JSON.stringify(answer, null, 2)}\n${end}`
      )
    );
  }
  expect(answer).toEqual(docExample(file, name));
}

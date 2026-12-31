import { expect } from "vitest";

const ID = "11111111-1111-4111-8111-111111111111";
/** One of each kind of JSON value, and near misses of what our checks read. */
const VALUES: unknown[] = [
  ...[null, true, false, 0, 1, -1, 1.5, 1e300],
  ...["", "text", "x".repeat(200), "x".repeat(201), "Workout not found"],
  ...[ID, ID.toUpperCase().replace("8111", "B111"), `${ID}\n`, `{${ID}}`],
  ...[ID.replace("-4", "-0"), ID.replace("-4", "-9"), ID.replace("-8", "-c")],
  ...["0", "f", "F"].map((digit) => ID.replace(/1|4|8/g, digit)),
  ...["2026-05-01T09:30:00Z", "2026-05-01T09:30:00.123456Z", "2026-05-01"],
  ...["2026-02-29T09:30:00Z", "2028-02-29T09:30:00Z", "2026-05-01T24:00:00Z"],
  ...["2026-05-01T09:30:00+02:00", "2026-05-01T09:30:00", "2026-05-01T09:30Z"],
  ...[[], ["text"], [null], {}, { text: "text" }, { text: [] }],
];

/** Every word that rules of the validation library name, as in "'a' | 'b'". */
export function wordsIn(rules: unknown): string[] {
  if (typeof rules !== "object" || rules === null) return [];
  return Object.entries(rules).flatMap(([key, value]) =>
    key === "unit" && typeof value === "string" ? [value] : wordsIn(value)
  );
}

type Path = (string | number)[];

function pathsIn(value: unknown, path: Path = []): Path[] {
  if (typeof value !== "object" || value === null) return [path];
  return [
    path,
    ...Object.entries(value).flatMap(([key, inside]) =>
      pathsIn(inside, [...path, Array.isArray(value) ? Number(key) : key])
    ),
  ];
}

function changed(sample: unknown, path: Path, change: (at: any) => void) {
  const whole = { answer: structuredClone(sample) };
  change(["answer", ...path].slice(0, -1).reduce((at: any, k) => at[k], whole));
  return whole.answer;
}

/**
 * `sample`, a complete good answer, and copies of it that differ in one place:
 * each value replaced by each other kind, left out, or with one more field.
 */
function* alteredAnswers(
  sample: unknown,
  words: string[]
): Generator<[string, unknown]> {
  yield ["the sample", sample];
  // Also each word with a letter less, which neither may take.
  const values = [
    ...VALUES,
    ...new Set(words.flatMap((word) => [word, word.slice(0, -1)])),
  ];
  for (const path of pathsIn(sample)) {
    const name = `answer.${path.join(".")}`;
    const key = path.at(-1) ?? "answer";
    for (const value of values) {
      const said = JSON.stringify(value).slice(0, 60);
      yield [
        `${name} = ${said}`,
        changed(sample, path, (at) => (at[key] = structuredClone(value))),
      ];
    }
    if (typeof key === "string" && path.length > 0) {
      yield [`${name} left out`, changed(sample, path, (at) => delete at[key])];
    }
    yield [
      `${name} with one more field`,
      changed(sample, path, (at) => {
        const inside = at[key];
        if (Array.isArray(inside)) inside.push(null);
        else if (typeof inside === "object" && inside) inside.more = "text";
      }),
    ];
  }
}

/**
 * That a small check says the same as the rules of the validation library for
 * `sample` and a few thousand altered copies. Every field of `sample` has to
 * matter to both, except inside the paths in `free`, which nothing checks.
 *
 * The copies have every word that the rules name. `words` are those that the
 * small check takes, so that it cannot take one that the rules do not.
 */
export function expectSameAnswers(
  check: (value: unknown) => boolean,
  rules: { allows: (value: unknown) => boolean; json: unknown },
  sample: unknown,
  { free = [], words = [] }: { free?: string[]; words?: string[] } = {}
): void {
  const different: string[] = [];
  const refused = new Set<string>();
  for (const [name, answer] of alteredAnswers(sample, [
    ...wordsIn(rules.json),
    ...words,
  ])) {
    const allowed = rules.allows(structuredClone(answer));
    if (check(answer) !== allowed) different.push(`${name}: ${!allowed}`);
    if (!allowed) refused.add(name.split(" ")[0]!);
  }
  expect(different).toEqual([]);
  expect(check(sample), "the sample itself").toBe(true);
  const unchecked = pathsIn(sample)
    .map((path) => `answer.${path.join(".")}`)
    .filter((name) => !refused.has(name))
    .filter((name) => !free.some((path) => name.startsWith(`answer.${path}`)));
  expect(unchecked, "fields that nothing checks").toEqual([]);
}

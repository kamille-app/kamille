import { expect, it } from "vitest";
import { body, safeParse } from "@/lib/validation";
import { parseBootstrap } from "./dashboard-schema";

/** The same rules for the validation library, which this check stands in for. */
const reference = body({
  user: body({
    id: "string >= 1",
    name: "string",
    email: "string",
    "firstName?": "string | null",
    "lastName?": "string | null",
    "username?": "string | null",
    "image?": "string | null",
    "accountType?": "string | null",
  }),
  "availableProviders?": "string[]",
  "storedTimeZone?": "string | null",
});

const user = { id: "demo", name: "Sophie", email: "sophie@example.com" };
const values = [null, "", "text", 0, 1, true, [], ["a"], ["a", 1], {}];
const userKeys = [
  ...["id", "name", "email", "firstName", "lastName"],
  ...["username", "image", "accountType", "undeclared"],
];
const without = (key: string) =>
  Object.fromEntries(Object.entries(user).filter(([name]) => name !== key));

const answers: unknown[] = [
  ...values,
  { user },
  { user, undeclared: 1 },
  ...values.map((value) => ({ user: value })),
  ...Object.keys(user).map((key) => ({ user: without(key) })),
  ...userKeys.flatMap((key) =>
    values.map((value) => ({ user: { ...user, [key]: value } }))
  ),
  ...["availableProviders", "storedTimeZone"].flatMap((key) =>
    values.map((value) => ({ user, [key]: value }))
  ),
];

it("accepts and keeps what the validation library would", () => {
  const accepted = answers.filter((answer) => {
    const expected = safeParse(reference, structuredClone(answer));
    const actual = parseBootstrap(structuredClone(answer));
    expect(actual, JSON.stringify(answer)).toEqual(
      expected.success ? expected.data : null
    );
    return expected.success;
  });
  expect(accepted.length).toBeGreaterThan(10);
  expect(accepted.length).toBeLessThan(answers.length - 50);
});

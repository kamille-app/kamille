/** The account fields used by the dashboard. */
export type DashboardUser = {
  id: string;
  name: string;
  email: string;
  firstName?: string | null;
  lastName?: string | null;
  username?: string | null;
  image?: string | null;
  accountType?: string | null;
};

type Bootstrap = {
  user: DashboardUser;
  availableProviders?: string[];
  /** Absent if the read failed. Null means the account has no saved zone. */
  storedTimeZone?: string | null;
};

type Rule = (value: unknown) => boolean;
const text: Rule = (value) => typeof value === "string";
const textOrNull: Rule = (value) => value === null || text(value);

const userFields: Record<keyof DashboardUser, { rule: Rule; must?: true }> = {
  id: { rule: (value) => text(value) && value !== "", must: true },
  name: { rule: text, must: true },
  email: { rule: text, must: true },
  firstName: { rule: textOrNull },
  lastName: { rule: textOrNull },
  username: { rule: textOrNull },
  image: { rule: textOrNull },
  accountType: { rule: textOrNull },
};

const bootstrapFields: Record<keyof Bootstrap, { rule: Rule; must?: true }> = {
  user: { rule: (value) => pick(value, userFields) !== null, must: true },
  availableProviders: {
    rule: (value) => Array.isArray(value) && value.every(text),
  },
  storedTimeZone: { rule: textOrNull },
};

/** Only the named fields, or null when one is missing or of another kind. */
function pick(
  data: unknown,
  fields: Record<string, { rule: Rule; must?: true }>
): Record<string, unknown> | null {
  if (typeof data !== "object" || data === null) return null;
  const picked: Record<string, unknown> = {};
  for (const [key, { rule, must }] of Object.entries(fields)) {
    if (!Object.hasOwn(data, key)) {
      if (must) return null;
      continue;
    }
    const value = (data as Record<string, unknown>)[key];
    if (!rule(value)) return null;
    picked[key] = value;
  }
  return picked;
}

/**
 * The answer that every signed-in page waits for, or null when it is not one.
 * Checked by hand: the validation library is far larger than the rest of what
 * the first page needs. The test compares the two.
 */
export function parseBootstrap(data: unknown): Bootstrap | null {
  const bootstrap = pick(data, bootstrapFields);
  return (
    bootstrap &&
    ({ ...bootstrap, user: pick(bootstrap.user, userFields) } as Bootstrap)
  );
}

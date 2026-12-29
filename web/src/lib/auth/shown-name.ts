/** The names of an account, and what may happen to them. */

type Names = {
  name?: string | null;
  firstName?: string | null;
  lastName?: string | null;
};

/** The same words as on sign-up. */
export const FIRST_NAME_REQUIRED = "Enter your first name.";

/**
 * The first and last name the profile form shows. An account with neither,
 * such as an older one from Google, gets them from its full name. With one of
 * the two the other is really empty, and the full name must not fill it.
 */
export function shownName(user: Names): {
  firstName: string;
  lastName: string;
} {
  if (user.firstName || user.lastName) {
    return { firstName: user.firstName ?? "", lastName: user.lastName ?? "" };
  }
  const [first = "", ...rest] = (user.name ?? "").trim().split(/\s+/);
  return { firstName: first, lastName: rest.join(" ") };
}

/** What a sign-in with Google or Apple adds to an account without names. */
export function missingNames(user: Names): {
  firstName?: string;
  lastName?: string;
} {
  if (user.firstName || user.lastName) {
    return {};
  }
  const { firstName, lastName } = shownName(user);
  return { ...(firstName && { firstName }), ...(lastName && { lastName }) };
}

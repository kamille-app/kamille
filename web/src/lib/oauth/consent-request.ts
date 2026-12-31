/** An authorization request, by the names OAuth gives its parameters. */
export type AuthorizationRequest = Record<string, string>;

/**
 * The request in a page's address, or null if a name appears more than once,
 * which RFC 6749 (section 3.1) doesn't allow.
 */
export function parseRequest(search: string): AuthorizationRequest | null {
  const entries = [...new URLSearchParams(search)];
  const names = new Set(entries.map(([name]) => name));
  return names.size === entries.length ? Object.fromEntries(entries) : null;
}

/**
 * What the page posts: the request the server answered with, which is the one
 * on screen, and the decision about it.
 */
export function decisionBody(
  info: { request: AuthorizationRequest; scopes: Array<"read" | "write"> },
  approve: boolean,
  allowWrite: boolean
) {
  const grantedScope =
    allowWrite && info.scopes.includes("write") ? "read write" : "read";
  return { ...info.request, approve, grantedScope };
}

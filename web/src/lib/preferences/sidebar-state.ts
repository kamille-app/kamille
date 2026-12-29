/**
 * The desktop sidebar's kept state: open, or collapsed to its icon rail.
 * Without the cookie the sidebar is open.
 */
export const SIDEBAR_COOKIE_NAME = "sidebar_state";
const SIDEBAR_COOKIE_MAX_AGE = 60 * 60 * 24 * 365;

/** The last value written in this tab, newer than any initial value. */
let writtenThisLoad: boolean | undefined;

export function sidebarOpenFromCookieValue(
  value: string | null | undefined
): boolean {
  return value !== "false";
}

/** Reads the kept state from a `Cookie` header or `document.cookie`. */
export function sidebarOpenFromCookieHeader(
  header: string | null | undefined
): boolean {
  for (const part of (header ?? "").split(";")) {
    const separator = part.indexOf("=");
    if (separator === -1) {
      continue;
    }
    if (part.slice(0, separator).trim() === SIDEBAR_COOKIE_NAME) {
      return sidebarOpenFromCookieValue(part.slice(separator + 1).trim());
    }
  }
  return true;
}

export function writeSidebarOpenCookie(open: boolean): void {
  writtenThisLoad = open;
  document.cookie = `${SIDEBAR_COOKIE_NAME}=${open}; path=/; max-age=${SIDEBAR_COOKIE_MAX_AGE}; samesite=lax`;
}

/**
 * The state a newly mounted sidebar starts in: what was chosen in this tab,
 * else the current browser cookie.
 */
export function initialSidebarOpen(): boolean {
  return (
    writtenThisLoad ??
    (typeof document === "undefined"
      ? true
      : sidebarOpenFromCookieHeader(document.cookie))
  );
}

/** For tests. */
export function resetSidebarOpenMemory(): void {
  writtenThisLoad = undefined;
}

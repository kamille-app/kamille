/**
 * The account's time zone, `user_preferences.preferences.timezone`. The
 * browser saves its own IANA zone when the app loads and the stored one
 * differs (see `TimeZoneSync`). Server code that has no viewer's clock reads
 * it: summary emails at 07:00 local, `accountToday`, the weekly check-in job,
 * and analytics or training-week requests that did not send a zone.
 *
 * Pure helpers, safe in the browser.
 */

const TIME_ZONE_NAME = /^[A-Za-z0-9_+\-/]{1,64}$/;

/**
 * The zone's canonical IANA spelling, or null when `Intl` does not know it.
 * Offsets such as `+02:00` and anything that is not a zone name are refused.
 */
export function canonicalTimeZone(value: unknown): string | null {
  if (typeof value !== "string") {
    return null;
  }
  const trimmed = value.trim();
  if (!TIME_ZONE_NAME.test(trimmed)) {
    return null;
  }
  try {
    const resolved = new Intl.DateTimeFormat("en-US", {
      timeZone: trimmed,
    }).resolvedOptions().timeZone;
    return TIME_ZONE_NAME.test(resolved) ? resolved : null;
  } catch {
    return null;
  }
}

function asRecord(value: unknown): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return {};
  }
  return value as Record<string, unknown>;
}

/** Sets `timezone` and keeps every sibling key in the preferences object. */
export function mergeStoredTimeZone(
  stored: unknown,
  timeZone: string
): Record<string, unknown> {
  return { ...asRecord(stored), timezone: timeZone };
}

/**
 * The zone to save, or null when nothing should be sent: the browser's zone
 * is unknown or invalid, or the stored one already matches. `stored` is
 * undefined when this page load does not know it, which also sends nothing.
 */
export function timeZoneToSave(
  stored: string | null | undefined,
  browser: string | null | undefined
): string | null {
  if (stored === undefined) {
    return null;
  }
  const zone = canonicalTimeZone(browser);
  if (!zone || zone === stored) {
    return null;
  }
  return zone;
}

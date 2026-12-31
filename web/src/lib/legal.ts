/**
 * Facts the privacy policy and the terms share. Change the date whenever the
 * text of either page changes.
 */
export const LEGAL_CONTACT_EMAIL = "privacy@kamille.app";

/**
 * ISO date of the last change to either page. The `about` example in
 * `docs/api-v1/settings.md` repeats it; a guard test compares the two.
 */
export const LEGAL_LAST_UPDATED = "2026-12-31";

/** `LEGAL_LAST_UPDATED` as people read it, e.g. "December 16, 2026". */
export function legalLastUpdatedLabel(): string {
  const [year, month, day] = LEGAL_LAST_UPDATED.split("-").map(Number);
  return new Date(Date.UTC(year, month - 1, day)).toLocaleDateString("en-US", {
    year: "numeric",
    month: "long",
    day: "numeric",
    timeZone: "UTC",
  });
}

export const PRIVACY_PATH = "/privacy";
export const TERMS_PATH = "/terms";

/** Use the browser's actual origin. A missing origin gets the self-hosted copy. */
export function isHostedKamille(origin = globalThis.location?.origin): boolean {
  return origin === "https://kamille.app";
}

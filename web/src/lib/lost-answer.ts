/**
 * Whether a request ended without an answer: `fetch` rejects with a TypeError
 * when the connection drops. The server may have done what it was asked, so
 * this is not a refusal.
 */
export function lostAnswer(error: unknown): boolean {
  return error instanceof TypeError;
}

/**
 * What to say when a save that would be there twice if it were sent again did
 * not work: the server's own words, or `Couldn't tell whether ${what}` with
 * where to `check` first. The caller reads that list again.
 */
export function saveFailure(error: Error, what: string, check: string): string {
  return lostAnswer(error)
    ? `Couldn't tell whether ${what}: the connection dropped. Check ${check}.`
    : error.message;
}

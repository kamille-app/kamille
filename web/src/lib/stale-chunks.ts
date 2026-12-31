/**
 * A tab opened before a release asks for files that only the older build had.
 * Reloading the page fetches the new build. These decide when to do that.
 */

const RELOADED_AT = "kamille.chunk-reload";
/** A second failure this soon is not fixed by another reload. */
const RECENT_MS = 5 * 60_000;

// What the browsers and Vite's preload helper say when a file of the build
// cannot be loaded. An API request that fails has other messages, such as
// "Failed to fetch" alone, and so does an error thrown by a loaded file.
const CHUNK_FAILURE = new RegExp(
  [
    "^Failed to fetch dynamically imported module",
    "^error loading dynamically imported module",
    "^Importing a module script failed",
    "is not a valid JavaScript MIME type",
    "^Unable to preload CSS for ",
  ].join("|")
);

export function isChunkLoadError(error: unknown): error is Error {
  return error instanceof Error && CHUNK_FAILURE.test(error.message);
}

type Page = {
  navigator: Pick<Navigator, "onLine">;
  sessionStorage: Pick<Storage, "getItem" | "setItem">;
  location: Pick<Location, "reload">;
};

/**
 * Call it with an error that has already replaced the page, not with every
 * failed import: a link under the pointer loads its page early, and a reload
 * then would discard what someone is typing.
 *
 * The router changes the address before it loads a page, so a reload opens the
 * page the person was going to.
 *
 * @returns whether the page is reloading. If not, show the error.
 */
export function reloadForMissingChunk(
  error: unknown,
  page: Page = window
): boolean {
  if (!isChunkLoadError(error) || !page.navigator.onLine) {
    return false;
  }
  try {
    const now = Date.now();
    const last = Number(page.sessionStorage.getItem(RELOADED_AT) ?? Number.NaN);
    if (Math.abs(now - last) < RECENT_MS) {
      return false;
    }
    page.sessionStorage.setItem(RELOADED_AT, String(now));
  } catch {
    // Without a record of this reload, the next page could reload again.
    return false;
  }
  page.location.reload();
  return true;
}

/**
 * TanStack Router reloads by itself, also while offline, when the component of
 * a page is missing. It does so once for each message, which it keeps under
 * this key. Setting the key first leaves the decision to
 * `reloadForMissingChunk`, so that one failure never reloads twice.
 */
export function takeOverRouterReload(page: Window = window): void {
  page.addEventListener("vite:preloadError", ({ payload }) => {
    if (!isChunkLoadError(payload)) {
      return;
    }
    try {
      page.sessionStorage.setItem(
        `tanstack_router_reload:${payload.message}`,
        "1"
      );
    } catch {
      // The router cannot use the storage either.
    }
  });
}

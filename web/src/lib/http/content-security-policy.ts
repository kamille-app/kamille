/** Browser policy for the static app and its optional request reports. */
/** Style, TileJSON, tiles, glyphs and sprites of the route map. */
const OPENFREEMAP = "https://tiles.openfreemap.org";

/**
 * Image hosts the browser loads directly. Everything we store is served from
 * this site or the storage hosts. These are the outside sources that are
 * shown before (or instead of) a stored copy:
 * - TMDB posters and backdrops.
 * - Spotify artwork (album art on i.scdn.co, playlist covers on mosaic.scdn.co
 *   and *.spotifycdn.com).
 * - Hardcover book covers in search results, and on a shelf until the cover
 *   has been copied into storage.
 * - Google account pictures until they have been copied into storage.
 * Any other host shows up as a report-only violation, which is the point.
 */
const IMAGE_HOSTS = [
  "https://image.tmdb.org",
  "https://*.scdn.co",
  "https://*.spotifycdn.com",
  "https://assets.hardcover.app",
  "https://*.googleusercontent.com",
  // "Choose another picture" shows Open Food Facts' own small pictures.
  "https://images.openfoodfacts.org",
];

type Directives = Array<[string, ...string[]]>;

function serialize(directives: Directives): string {
  return directives.map((parts) => parts.join(" ")).join("; ");
}

/**
 * Only scripts that TanStack renders with the page's own nonce may run
 * inline. WebAssembly is needed by the local barcode reader.
 */
export function enforcedContentSecurityPolicy(nonce?: string): string {
  return serialize([
    ["default-src", "'self'"],
    [
      "script-src",
      "'self'",
      ...(nonce ? [`'nonce-${nonce}'`] : []),
      "'wasm-unsafe-eval'",
    ],
    ["script-src-attr", "'none'"],
    ["style-src", "'self'", "'unsafe-inline'"],
    ["img-src", "'self'", "data:", "https:", "blob:"],
    ["font-src", "'self'", "data:"],
    ["connect-src", "'self'", "https:"],
    ["object-src", "'none'"],
    // XFO equivalent: no framing by other sites.
    ["frame-ancestors", "'none'"],
    ["base-uri", "'self'"],
    ["form-action", "'self'"],
    ["upgrade-insecure-requests"],
  ]);
}

export const ENFORCED_CONTENT_SECURITY_POLICY = enforcedContentSecurityPolicy();

/** `process.env`, or the two storage variables from it. */
type StorageEnv = Readonly<Record<string, string | undefined>>;

/**
 * Origins of the object storage the browser talks to: `S3_ENDPOINT` for
 * presigned uploads and the view route's redirect, `S3_PUBLIC_BASE_URL` for
 * public files. Unset or unparsable values are skipped.
 */
export function storageOrigins(env: StorageEnv): string[] {
  const origins = new Set<string>();
  for (const value of [env.S3_ENDPOINT, env.S3_PUBLIC_BASE_URL]) {
    const text = value?.trim();
    if (!text) {
      continue;
    }
    try {
      const url = new URL(text);
      if (url.protocol === "https:" || url.protocol === "http:") {
        origins.add(url.origin);
      }
    } catch {
      // Not a URL: leave it out rather than send a broken header.
    }
  }
  return [...origins];
}

/**
 * This separate policy observes image and network requests. It is shared
 * across requests, so leave inline script checks to the enforced header.
 * Browsers ignore upgrade-insecure-requests in report-only mode.
 */
export function reportOnlyContentSecurityPolicy(env: StorageEnv): string {
  const storage = storageOrigins(env);
  return serialize([
    ["default-src", "'self'"],
    ["script-src", "'self'", "'unsafe-inline'", "'wasm-unsafe-eval'"],
    ["script-src-attr", "'none'"],
    ["style-src", "'self'", "'unsafe-inline'"],
    ["img-src", "'self'", "data:", "blob:", ...storage, ...IMAGE_HOSTS],
    ["font-src", "'self'", "data:"],
    ["connect-src", "'self'", OPENFREEMAP, ...storage],
    ["worker-src", "'self'"],
    ["object-src", "'none'"],
    ["frame-ancestors", "'none'"],
    ["base-uri", "'self'"],
    ["form-action", "'self'"],
  ]);
}

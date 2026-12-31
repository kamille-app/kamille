/** Browser policy for the static app. */
/** Style, TileJSON, tiles, glyphs and sprites of the route map. */
export const MAP_TILES = "https://tiles.openfreemap.org";

type Directives = Array<[string, ...string[]]>;

function serialize(directives: Directives): string {
  return directives.map((parts) => parts.join(" ")).join("; ");
}

/**
 * Where the page may connect besides its own origin. Uploads go straight to
 * object storage. Only the API knows that address, so any HTTPS host stays
 * allowed until the operator names it.
 */
export function connectSources(storage?: string, api?: string): string[] {
  if (!storage) return ["https:"];
  return checked([...new Set([api, MAP_TILES, storage])].filter((s) => !!s));
}

function checked(sources: (string | undefined)[]): string[] {
  return sources.map((source) => {
    if (!source || !/^https:\/\/[a-z0-9.*-]+(?::\d+)?$/.test(source))
      throw new Error("Expected HTTPS origins in connect-src");
    return source;
  });
}

/** Read the sources back from a finished policy. */
export function policyConnectSources(policy: string): string[] {
  const list = /(?:^|; )connect-src 'self' ([^;]+)/.exec(policy)?.[1];
  return list === "https:" ? [list] : checked((list ?? "").split(" "));
}

/**
 * Only scripts that TanStack renders with the page's own nonce may run
 * inline. WebAssembly is needed by the local barcode reader.
 */
export function enforcedContentSecurityPolicy(
  nonce?: string,
  connect: readonly string[] = connectSources()
): string {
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
    // Artwork, activity photos and account pictures can come from any host
    // that a provider names, so there is no complete list for images.
    ["img-src", "'self'", "data:", "https:", "blob:"],
    ["font-src", "'self'", "data:"],
    ["connect-src", "'self'", ...connect],
    ["object-src", "'none'"],
    // XFO equivalent: no framing by other sites.
    ["frame-ancestors", "'none'"],
    ["base-uri", "'self'"],
    ["form-action", "'self'"],
    ["upgrade-insecure-requests"],
  ]);
}

export const ENFORCED_CONTENT_SECURITY_POLICY = enforcedContentSecurityPolicy();

import {
  enforcedContentSecurityPolicy,
  policyConnectSources,
} from "../../../src/lib/http/content-security-policy";
import { publicTypes } from "./public-files";

type FilePin = { bytes: number; sha256: string };

/** Test inputs from one verified dist/spa/client build.
 * Pin the decoded file bytes (lowercase SHA-256 hex) and the raw _headers.
 * Keep each retained Website origin available for its lazy imports. */
export type WebsiteRelease = {
  origin: string;
  headers: string;
  shell: FilePin;
  assets: Readonly<Record<string, FilePin>>;
  publicFiles?: Readonly<Record<string, FilePin>>;
};

type Upstream = (request: Request) => Promise<Response>;
type Options = {
  current: WebsiteRelease;
  retained?: readonly WebsiteRelease[];
  appOrigin: string;
  backend: Upstream;
  website: (url: string, init: RequestInit) => Promise<Response>;
};

const pages = new Set([
  "/dashboard",
  "/dashboard/analytics",
  "/dashboard/books",
  "/dashboard/feed",
  "/dashboard/fitness",
  "/dashboard/fitness/live",
  "/dashboard/fitness/log",
  "/dashboard/fitness/routines",
  "/dashboard/health",
  "/dashboard/health/foods",
  "/dashboard/health/recipes/import",
  "/dashboard/health/recipes/new",
  "/dashboard/integrations",
  "/dashboard/movies",
  "/dashboard/music",
  "/dashboard/nutrition",
  "/dashboard/productivity",
  "/dashboard/profile",
  "/dashboard/settings",
  "/dashboard/settings/account",
  "/dashboard/settings/connectors",
  "/dashboard/settings/fitness",
  "/dashboard/settings/muse",
  "/dashboard/settings/notifications",
  "/dashboard/settings/social",
  "/dashboard/settings/weather",
  "/dashboard/spotify",
  "/dashboard/tasks",
  "/dashboard/travel",
]);

function dashboard(path: string) {
  const page = path.replace(/\/$/, "");
  if (pages.has(page)) return true;
  if (/^\/dashboard\/music\/playlists\/[A-Za-z0-9_-]+$/.test(page)) return true;
  const id =
    /^\/dashboard\/(?:fitness\/(?:log|routines|workouts)\/([^/]+)|health\/recipes\/([^/]+)(?:\/edit)?)$/.exec(
      page
    );
  if (id)
    return /^[\da-f]{8}-(?:[\da-f]{4}-){3}[\da-f]{12}$/i.test(id[1] ?? id[2]);
  // Exercise names can contain a URL-encoded slash.
  return /^\/dashboard\/fitness\/exercises\/[^/]+$/.test(page);
}

// The direct listener owns requests outside the website. In particular a
// provider callback under /api is a backend request even for a navigation.
// Its redirect destination is a page and must survive a full document load.
export function directPage(path: string) {
  return (
    path === "/" ||
    /^\/(?:logout|privacy|terms|reset-password|oauth\/consent)\/?$/.test(
      path
    ) ||
    /^\/u\/(?:id\/)?[^/]+\/?$/.test(path) ||
    dashboard(path)
  );
}

// Never pass through Website cookies, redirects, cache directives, injected
// scripts or a different policy. Use only the release's trusted static rule.
function securityHeaders(raw: string) {
  const required = new Set([
    "strict-transport-security",
    "cross-origin-opener-policy",
    "x-frame-options",
    "x-content-type-options",
    "referrer-policy",
    "permissions-policy",
    "content-security-policy",
  ]);
  const [pattern, ...lines] = raw.trim().split(/\r?\n/);
  const headers = new Headers();
  for (const line of lines) {
    const key = line.split(":", 1)[0].trim().toLowerCase();
    if (!line.includes(":") || !required.delete(key))
      throw new Error("Unexpected Website header");
    headers.set(key, line.slice(line.indexOf(":") + 1).trim());
  }
  const csp = headers.get("content-security-policy") ?? "";
  const base = csp.replace(/ 'sha256-[A-Za-z0-9+/]{43}='/g, "");
  if (
    pattern !== "/*" ||
    required.size ||
    base === csp ||
    base !==
      enforcedContentSecurityPolicy(undefined, policyConnectSources(csp)) ||
    headers.get("x-content-type-options") !== "nosniff"
  )
    throw new Error("Invalid Website security rule");
  return headers;
}

function file(
  release: WebsiteRelease,
  path: string,
  pin: FilePin,
  headers: Headers
) {
  const origin = new URL(release.origin);
  if (
    origin.protocol !== "https:" ||
    origin.href !== origin.origin + "/" ||
    !/^[a-f0-9]{64}$/.test(pin.sha256) ||
    !Number.isSafeInteger(pin.bytes) ||
    pin.bytes < 1 ||
    pin.bytes > 4 * 1024 * 1024
  )
    throw new Error("Invalid Website release");
  return { ...pin, url: origin.origin + path, headers };
}

type StaticFile = ReturnType<typeof file>;

async function verifiedBytes(response: Response, pin: StaticFile) {
  if (!response.body) throw new Error("Empty Website response");
  const bytes = new Uint8Array(pin.bytes);
  const reader = response.body.getReader();
  let offset = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      bytes.set(value, offset);
      offset += value.byteLength;
    }
  } finally {
    reader.releaseLock();
  }
  const digest = new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
  const hex = Array.from(digest, (byte) =>
    byte.toString(16).padStart(2, "0")
  ).join("");
  if (offset !== pin.bytes || hex !== pin.sha256)
    throw new Error("Website release mismatch");
  return bytes;
}

/** Local smoke adapter. Leave backend requests intact, including streams and redirects. */
export function createDashboardEdge({
  current,
  retained = [],
  appOrigin,
  backend,
  website,
}: Options): Upstream {
  const shell = file(
    current,
    "/index.html",
    current.shell,
    securityHeaders(current.headers)
  );
  const assets = new Map<string, StaticFile>();
  const publicFiles = new Map<string, StaticFile>();
  if (!current.publicFiles) throw new Error("Missing public file pins");
  for (const [path, pin] of Object.entries(current.publicFiles ?? {})) {
    if (!publicTypes(path)) throw new Error("Unexpected public Website file");
    publicFiles.set(path, file(current, path, pin, shell.headers));
  }
  const app = new URL(appOrigin);
  const origins = new Set([app.hostname.replace(/\.$/, "") + ":" + app.port]);
  for (const release of [current, ...retained]) {
    // Publishing over a retained site can strand tabs that still need its
    // lazy chunks. Treat a DNS root dot as the same HTTPS host.
    const { hostname, port } = new URL(release.origin);
    const key = hostname.replace(/\.$/, "") + ":" + port;
    if (origins.has(key))
      throw new Error("Each release needs a distinct Website origin");
    origins.add(key);
    const headers = securityHeaders(release.headers);
    for (const [path, pin] of Object.entries(release.assets)) {
      if (!/^\/assets\/[\w.-]+-[\w-]{8}\.(?:js|css|wasm)$/.test(path))
        throw new Error("Expected a fingerprinted Website asset");
      const candidate = file(release, path, pin, headers);
      const known = assets.get(path);
      if (!known) assets.set(path, candidate);
      else if (known.sha256 !== pin.sha256 || known.bytes !== pin.bytes)
        throw new Error("Conflicting Website assets");
    }
  }

  return async (request) => {
    const { origin, pathname } = new URL(request.url);
    if (origin !== appOrigin) return new Response(null, { status: 400 });
    if (/^\/_serverFn(?:\/|$)/.test(pathname))
      return new Response(null, { status: 404 });
    if (!["GET", "HEAD"].includes(request.method)) return backend(request);

    const publicFile = publicFiles.get(pathname);
    const asset = assets.get(pathname) ?? publicFile;
    if (!asset && !directPage(pathname)) return backend(request);

    const pin = asset ?? shell;
    let status = 502;
    let upstream: Response | undefined;
    try {
      // A fresh GET even for HEAD lets us verify the exact release. No
      // request headers, search parameters or user-supplied URL components.
      const init: RequestInit = {
        method: "GET",
        redirect: "error",
        credentials: "omit",
        referrerPolicy: "no-referrer",
        signal: AbortSignal.timeout(3000),
      };
      upstream = await website(pin.url, init);
      const mime = upstream.headers
        .get("content-type")
        ?.split(";")[0]
        .trim()
        .toLowerCase();
      const matches = publicFile
        ? mime && publicTypes(pathname)?.includes(mime)
        : !asset
          ? mime === "text/html"
          : pathname.endsWith(".css")
            ? mime === "text/css"
            : pathname.endsWith(".wasm")
              ? mime === "application/wasm"
              : mime === "text/javascript" || mime === "application/javascript";
      if (upstream.status !== 200 || upstream.redirected || !mime || !matches)
        throw new Error("Unexpected Website response");
      const bytes = await verifiedBytes(upstream, pin);
      const headers = new Headers(pin.headers);
      headers.set("Content-Type", asset ? mime : "text/html; charset=utf-8");
      headers.set(
        "Cache-Control",
        publicFile
          ? "public, max-age=0, must-revalidate"
          : asset
            ? "public, max-age=31536000, immutable"
            : "private, no-store"
      );
      return new Response(request.method === "HEAD" ? null : bytes, {
        headers,
      });
    } catch {
      void upstream?.body?.cancel().catch(() => {});
      if (upstream?.status === 404) status = 404;
    }
    return new Response(null, {
      status,
      headers: { "Cache-Control": "no-store" },
    });
  };
}

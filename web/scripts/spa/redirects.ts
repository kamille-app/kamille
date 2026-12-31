import { httpsOrigin } from "../../src/lib/https-origin.ts";

type Origins = { api?: string; admin?: string; storage?: string };

/** Check the build settings. The admin site only exists beside a separate API. */
export function siteOrigins(env: Record<string, string | undefined>): Origins {
  const api = httpsOrigin(
    "VITE_KAMILLE_API_ORIGIN",
    env.VITE_KAMILLE_API_ORIGIN
  );
  const admin = httpsOrigin(
    "VITE_KAMILLE_ADMIN_ORIGIN",
    env.VITE_KAMILLE_ADMIN_ORIGIN
  );
  if (admin && !api)
    throw new Error(
      "VITE_KAMILLE_ADMIN_ORIGIN requires VITE_KAMILLE_API_ORIGIN"
    );
  const storage = httpsOrigin(
    "VITE_KAMILLE_STORAGE_ORIGIN",
    env.VITE_KAMILLE_STORAGE_ORIGIN
  );
  return { api, admin, storage };
}

// A page with children or a parameter covers everything below it. Other
// pages match exactly, so /oauth/consent never claims the API's OAuth paths.
function pageRules(pages: readonly string[]) {
  const sources: string[] = [];
  const sections: string[] = [];
  for (const page of [...pages].sort()) {
    if (sections.some((section) => page.startsWith(section))) continue;
    const parameter = page.indexOf("$");
    if (parameter >= 0) {
      const section = page.slice(0, parameter);
      sections.push(section);
      sources.push(section + "*");
    } else if (pages.some((other) => other.startsWith(page + "/"))) {
      sections.push(page + "/");
      sources.push(page, page + "/*");
    } else {
      sources.push(page, page + "/");
    }
  }
  return sources.map((source) => `${source} /index.html 200`);
}

/** Rules for a static host in front of a separate API. The first match wins. */
export function redirectRules(
  { api, admin }: { api: string; admin?: string },
  pages: readonly string[]
): string {
  return [
    // A redirected probe must report the API's own readiness.
    ...["/healthz", "/readyz", "/api/healthz"].map(
      (path) => `${path} ${api}/readyz 302`
    ),
    // 307 keeps the method and body of writes, webhooks and token requests.
    `/api/* ${api}/api/:splat 307`,
    `/.well-known/* ${api}/.well-known/:splat 307`,
    ...[
      "/mcp",
      "/oauth/authorize",
      "/oauth/register",
      "/oauth/token",
      "/oauth/revoke",
    ].map((path) => `${path} ${api}${path} 307`),
    // Keep these ahead of the dashboard pages.
    ...(admin
      ? [
          `/dashboard/admin ${admin}/ 302`,
          `/dashboard/admin/* ${admin}/:splat 302`,
        ]
      : []),
    ...pageRules(pages),
    "",
  ].join("\n");
}

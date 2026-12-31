// @vitest-environment node
import { readFileSync } from "node:fs";
import { expect, it } from "vitest";
import { directPage } from "./edge/handler.ts";
import { pageRoutes } from "./pages.ts";
import { redirectRules, siteOrigins } from "./redirects.ts";

const api = "https://api.example.com";
const admin = "https://admin.example.com";
const storage = "https://storage.example.com";
const expected = readFileSync(
  new URL("./fixtures/split-origin.redirects", import.meta.url),
  "utf8"
);

// A static host applies the first rule whose source matches the whole path.
function resolveRule(rules: string, path: string) {
  for (const rule of rules.trim().split("\n")) {
    const [source, target, status] = rule.split(" ");
    const prefix = source.endsWith("*") ? source.slice(0, -1) : undefined;
    if (prefix === undefined ? path !== source : !path.startsWith(prefix))
      continue;
    const splat = prefix === undefined ? "" : path.slice(prefix.length);
    return `${status} ${target.replace(":splat", splat)}`;
  }
  return undefined;
}

it("generates exactly the expected split-origin rules", () => {
  expect(redirectRules({ api, admin }, pageRoutes())).toBe(expected);
  expect(redirectRules({ api }, pageRoutes())).toBe(
    expected.replace(/^\/dashboard\/admin.*\n/gm, "")
  );
});

it("serves the shell for every page route and nothing from the API", () => {
  const rules = redirectRules({ api, admin }, pageRoutes());
  const pages = pageRoutes();
  expect(pages).toContain("/dashboard/fitness/log/$id");
  for (const page of pages) {
    const path = page.replace(/\$\w+/, "11111111-1111-4111-8111-111111111111");
    for (const url of [path, path + "/"]) {
      expect(directPage(url), url).toBe(true);
      expect(resolveRule(rules, url), url).toBe("200 /index.html");
    }
  }
  for (const path of [
    "/api/oauth/consent",
    "/.well-known/oauth-authorization-server",
    "/mcp",
    "/oauth/authorize",
    "/oauth/register",
    "/oauth/token",
    "/oauth/revoke",
  ])
    expect(resolveRule(rules, path), path).toBe(`307 ${api}${path}`);
  for (const path of ["/healthz", "/readyz", "/api/healthz"])
    expect(resolveRule(rules, path), path).toBe(`302 ${api}/readyz`);
  expect(resolveRule(rules, "/dashboard/admin")).toBe(`302 ${admin}/`);
  expect(resolveRule(rules, "/dashboard/admin/users")).toBe(
    `302 ${admin}/users`
  );
  for (const path of ["/unknown", "/oauth/other", "/privacy/more"])
    expect(resolveRule(rules, path), path).toBeUndefined();
});

it("covers a new page without a second list", () => {
  const rules = redirectRules({ api }, [
    "/about",
    "/team/$id",
    "/team/$id/edit",
  ]);
  expect(rules.split("\n").slice(-4)).toEqual([
    "/about /index.html 200",
    "/about/ /index.html 200",
    "/team/* /index.html 200",
    "",
  ]);
});

it("accepts only bare HTTPS origins and leaves blank settings unset", () => {
  expect(
    siteOrigins({ VITE_KAMILLE_API_ORIGIN: "", VITE_KAMILLE_ADMIN_ORIGIN: "" })
  ).toEqual({ api: "", admin: "", storage: "" });
  expect(
    siteOrigins({
      VITE_KAMILLE_API_ORIGIN: api,
      VITE_KAMILLE_ADMIN_ORIGIN: admin,
      VITE_KAMILLE_STORAGE_ORIGIN: storage,
    })
  ).toEqual({ api, admin, storage });
  for (const invalid of [
    "http://site.example.com",
    "https://site.example.com/",
    "https://site.example.com/path",
    "https://user:pass@site.example.com",
    "https://site.example.com?x=1",
    "https://site.example.com\n/* https://other.example.com 302",
    "https://",
    "site.example.com",
  ]) {
    expect(() => siteOrigins({ VITE_KAMILLE_API_ORIGIN: invalid })).toThrow(
      "VITE_KAMILLE_API_ORIGIN must be an HTTPS origin"
    );
    expect(() =>
      siteOrigins({
        VITE_KAMILLE_API_ORIGIN: api,
        VITE_KAMILLE_ADMIN_ORIGIN: invalid,
      })
    ).toThrow("VITE_KAMILLE_ADMIN_ORIGIN must be an HTTPS origin");
    expect(() => siteOrigins({ VITE_KAMILLE_STORAGE_ORIGIN: invalid })).toThrow(
      "VITE_KAMILLE_STORAGE_ORIGIN must be an HTTPS origin"
    );
  }
  expect(() => siteOrigins({ VITE_KAMILLE_ADMIN_ORIGIN: admin })).toThrow(
    "requires VITE_KAMILLE_API_ORIGIN"
  );
});

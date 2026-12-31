import { describe, expect, it } from "vitest";
import {
  ENFORCED_CONTENT_SECURITY_POLICY,
  connectSources,
  enforcedContentSecurityPolicy,
  policyConnectSources,
} from "./content-security-policy";

function directive(policy: string, name: string): string[] {
  const found = policy
    .split(";")
    .map((part) => part.trim().split(/\s+/))
    .find(([key]) => key === name);
  return found ? found.slice(1) : [];
}

describe("enforced policy", () => {
  it("blocks plugins and no longer names the Simple Icons CDN", () => {
    expect(directive(ENFORCED_CONTENT_SECURITY_POLICY, "object-src")).toEqual([
      "'none'",
    ]);
    expect(ENFORCED_CONTENT_SECURITY_POLICY).not.toContain("simpleicons");
  });

  it("limits inline scripts to the current page and allows the scanner", () => {
    const nonce = "test1234";
    const html = enforcedContentSecurityPolicy(nonce);
    expect(directive(html, "script-src")).toContain("'nonce-test1234'");
    expect(ENFORCED_CONTENT_SECURITY_POLICY).not.toContain("nonce-");
    for (const policy of [html, ENFORCED_CONTENT_SECURITY_POLICY]) {
      const scripts = directive(policy, "script-src");
      expect(scripts).not.toContain("'unsafe-inline'");
      expect(scripts).not.toContain("'unsafe-eval'");
      expect(scripts).toContain("'wasm-unsafe-eval'");
      expect(scripts).not.toContain("https://static.cloudflareinsights.com");
      expect(directive(policy, "script-src-attr")).toEqual(["'none'"]);
    }
  });

  it("keeps the existing image and request sources", () => {
    expect(directive(ENFORCED_CONTENT_SECURITY_POLICY, "img-src")).toContain(
      "https:"
    );
    expect(
      directive(ENFORCED_CONTENT_SECURITY_POLICY, "connect-src")
    ).toContain("https:");
  });
});

describe("connections", () => {
  const storage = "https://storage.example.test";
  const api = "https://api.example.test";
  const sources = (...args: Parameters<typeof connectSources>) =>
    directive(
      enforcedContentSecurityPolicy(undefined, connectSources(...args)),
      "connect-src"
    );

  it("names every host once the storage origin is known", () => {
    const tiles = "https://tiles.openfreemap.org";
    expect(sources(storage)).toEqual(["'self'", tiles, storage]);
    expect(sources(storage, api)).toEqual(["'self'", api, tiles, storage]);
    expect(sources(api, api)).toEqual(["'self'", api, tiles]);
  });

  it("allows any HTTPS host while the storage origin is unknown", () => {
    for (const unknown of [undefined, ""])
      expect(sources(unknown, api)).toEqual(["'self'", "https:"]);
  });

  it("changes nothing but connections", () => {
    expect(
      enforcedContentSecurityPolicy(undefined, connectSources(storage)).replace(
        /connect-src [^;]+/,
        "connect-src 'self' https:"
      )
    ).toBe(ENFORCED_CONTENT_SECURITY_POLICY);
  });

  it("reads back only sources that a build can write", () => {
    for (const list of [connectSources(), connectSources(storage, api)])
      expect(
        policyConnectSources(enforcedContentSecurityPolicy(undefined, list))
      ).toEqual(list);
    for (const list of ["*", "http:", "https: *", "https://a.test/x", "data:"])
      expect(() =>
        policyConnectSources(enforcedContentSecurityPolicy(undefined, [list]))
      ).toThrow("connect-src");
    expect(() => connectSources("https://a.test;x")).toThrow("connect-src");
  });
});

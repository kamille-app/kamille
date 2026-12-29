import { describe, expect, it } from "vitest";
import {
  ENFORCED_CONTENT_SECURITY_POLICY,
  enforcedContentSecurityPolicy,
  reportOnlyContentSecurityPolicy,
  storageOrigins,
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

describe("report-only policy", () => {
  const env = {
    S3_ENDPOINT: "https://storage.example.test",
    S3_PUBLIC_BASE_URL: "https://cdn.example.test/bucket/",
  };

  it("drops unsafe-eval and keeps WebAssembly working", () => {
    const script = directive(
      reportOnlyContentSecurityPolicy(env),
      "script-src"
    );
    expect(script).not.toContain("'unsafe-eval'");
    expect(script).toContain("'wasm-unsafe-eval'");
  });

  it("names hosts instead of allowing every https host", () => {
    const policy = reportOnlyContentSecurityPolicy(env);
    for (const name of ["img-src", "connect-src"]) {
      expect(directive(policy, name)).not.toContain("https:");
      expect(directive(policy, name)).toEqual(
        expect.arrayContaining([
          "https://storage.example.test",
          "https://cdn.example.test",
        ])
      );
    }
    expect(directive(policy, "connect-src")).toContain(
      "https://tiles.openfreemap.org"
    );
  });

  it("leaves out directives browsers ignore in report-only mode", () => {
    expect(reportOnlyContentSecurityPolicy(env)).not.toContain(
      "upgrade-insecure-requests"
    );
  });
});

describe("storageOrigins", () => {
  it("keeps only the origin, once", () => {
    expect(
      storageOrigins({
        S3_ENDPOINT: "https://storage.example.test/",
        S3_PUBLIC_BASE_URL: "https://storage.example.test/bucket/public",
      })
    ).toEqual(["https://storage.example.test"]);
  });

  it("skips unset and unparsable values", () => {
    expect(storageOrigins({})).toEqual([]);
    expect(
      storageOrigins({ S3_ENDPOINT: "not a url", S3_PUBLIC_BASE_URL: " " })
    ).toEqual([]);
    expect(storageOrigins({ S3_ENDPOINT: "javascript:alert(1)" })).toEqual([]);
  });
});

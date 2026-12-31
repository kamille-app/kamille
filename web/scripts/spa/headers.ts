import { createHash } from "node:crypto";
import { enforcedContentSecurityPolicy } from "../../src/lib/http/content-security-policy.ts";

/** Covers only the site's own host unless the operator asks for more. */
export function hsts(value = "") {
  if (
    value &&
    !/^max-age=\d{1,10}(?:; includeSubDomains(?:; preload)?)?$/.test(value)
  )
    throw new Error(
      'VITE_KAMILLE_HSTS must look like "max-age=31536000; includeSubDomains"'
    );
  return value || "max-age=31536000";
}

export const securityHeaders = {
  "Strict-Transport-Security": hsts(),
  "Cross-Origin-Opener-Policy": "same-origin",
  "X-Frame-Options": "DENY",
  "X-Content-Type-Options": "nosniff",
  "Referrer-Policy": "strict-origin-when-cross-origin",
  // Same-origin barcode scans and location lookups in Weather settings.
  "Permissions-Policy":
    "camera=(self), microphone=(), geolocation=(self), interest-cohort=()",
};

// The published shell needs hashes for its inline theme and hydration scripts.
export function staticShell(
  rendered: string,
  transport?: string,
  connect?: readonly string[]
) {
  const html = new HTMLRewriter()
    .on("[nonce]", {
      element(element) {
        element.removeAttribute("nonce");
      },
    })
    .on('meta[property="csp-nonce"]', {
      element(element) {
        element.remove();
      },
    })
    .transform(rendered);

  // Inspect the final file. Script text can span several rewriter chunks.
  const hashes = new Set<string>();
  let script = "";
  new HTMLRewriter()
    .on("script:not([src])", {
      element(element) {
        script = "";
        element.onEndTag(() => {
          // HTML parsers normalize line endings before checking CSP.
          const text = script.replace(/\r\n?/g, "\n");
          const hash = createHash("sha256").update(text).digest("base64");
          hashes.add(`'sha256-${hash}'`);
        });
      },
      text(chunk) {
        script += chunk.text;
      },
    })
    .transform(html);

  const policy = enforcedContentSecurityPolicy(undefined, connect)
    .split("; ")
    .map((directive) =>
      directive.startsWith("script-src ")
        ? [directive, ...hashes].join(" ")
        : directive
    )
    .join("; ");
  if (
    !hashes.size ||
    !policy.includes("'sha256-") ||
    policy.includes("'nonce-")
  ) {
    throw new Error("Missing static script policy");
  }

  const headers = {
    ...securityHeaders,
    "Strict-Transport-Security": hsts(transport),
    "Content-Security-Policy": policy,
  };
  // Cover every URL that can be rewritten to the same shell.
  const rules = Object.entries(headers).map(
    ([name, value]) => `  ${name}: ${value}`
  );
  return { html, rules: ["/*", ...rules, ""].join("\n") };
}

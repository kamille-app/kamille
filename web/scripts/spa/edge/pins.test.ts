// @vitest-environment node
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  mkdirSync,
  mkdtempSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, it } from "vitest";
import { securityHeaders } from "../headers.ts";
import { ENFORCED_CONTENT_SECURITY_POLICY } from "../../../src/lib/http/content-security-policy.ts";
import type { WebsiteRelease } from "./handler.ts";

const origin = "https://release.example";
const js = "/assets/index-M78F_dgY.js";
const css = "/assets/theme-DLh2vd3a.css";
const wasm = "/assets/tool-IfNV709W.wasm";
const html =
  '<link rel="stylesheet" href="' +
  css +
  '"><script>go()</script><script type="module" src="' +
  js +
  '"></script>';
const hash = createHash("sha256").update("go()").digest("base64");
const policy = ENFORCED_CONTENT_SECURITY_POLICY.replace(
  /script-src [^;]+/,
  "$& 'sha256-" + hash + "'"
);
const headers = [
  "/*",
  ...Object.entries({
    ...securityHeaders,
    "Content-Security-Policy": policy,
  }).map(([key, value]) => "  " + key + ": " + value),
  "",
].join("\n");

let cwd: string;
let site: string;
beforeEach(() => {
  cwd = mkdtempSync(join(tmpdir(), "spa-pins-"));
  site = join(cwd, "dist/spa/client");
  mkdirSync(join(site, "assets"), { recursive: true });
  writeFileSync(join(site, "index.html"), html);
  writeFileSync(join(site, "_headers"), headers);
  writeFileSync(site + js, "// Été");
  writeFileSync(site + css, "body{}");
  writeFileSync(site + wasm, new Uint8Array([0, 255, 128]));
});
afterEach(() => rmSync(cwd, { recursive: true, force: true }));

function run(host = origin) {
  return spawnSync(
    "bun",
    ["--no-env-file", join(import.meta.dirname, "pins.ts"), host],
    { cwd, encoding: "utf8", env: { PATH: process.env.PATH } }
  );
}

it("emits one deterministic WebsiteRelease with only public fingerprints", () => {
  writeFileSync(site + "/assets/icon.svg", "ignore");
  writeFileSync(site + js + ".map", "ignore");
  writeFileSync(site + "/assets/old.js", "ignore");
  const result = run(origin + "/");
  expect(result.status, result.stderr).toBe(0);
  expect(result.stdout).toEqual(run().stdout);
  const release = JSON.parse(result.stdout) as WebsiteRelease;
  expect(release.origin).toBe(origin);
  expect(release.publicFiles?.["/assets/icon.svg"]?.bytes).toBe(6);
  expect(release.headers).toBe(headers);
  expect(release.shell).toEqual({
    bytes: Buffer.byteLength(html),
    sha256: createHash("sha256").update(html).digest("hex"),
  });
  expect(Object.keys(release.assets)).toEqual([js, css, wasm].sort());
  expect(release.assets[js].bytes).toBe(8);
  expect(release.assets[wasm]).toEqual({
    bytes: 3,
    sha256: createHash("sha256")
      .update(new Uint8Array([0, 255, 128]))
      .digest("hex"),
  });
});

it("accepts the connections that the build named, but no other source", () => {
  const named = headers.replace(
    "connect-src 'self' https:",
    "connect-src 'self' https://storage.example"
  );
  writeFileSync(join(site, "_headers"), named);
  const result = run();
  expect(result.status, result.stderr).toBe(0);
  expect((JSON.parse(result.stdout) as WebsiteRelease).headers).toBe(named);
  writeFileSync(
    join(site, "_headers"),
    headers.replace("connect-src 'self' https:", "connect-src 'self' *")
  );
  expect(run().stderr).toContain("connect-src");
});

it("accepts the HTTPS rule that the build chose, but no unknown value", () => {
  const chosen = headers.replace(
    "max-age=31536000",
    "max-age=600; includeSubDomains"
  );
  writeFileSync(join(site, "_headers"), chosen);
  const result = run();
  expect(result.status, result.stderr).toBe(0);
  expect((JSON.parse(result.stdout) as WebsiteRelease).headers).toBe(chosen);
  writeFileSync(
    join(site, "_headers"),
    headers.replace("max-age=31536000", "max-age=600; other")
  );
  expect(run().stderr).toContain("VITE_KAMILLE_HSTS");
});

it.each([
  "https://app.invalid",
  "https://user@site.example",
  "https://site.example/?key=x",
  "http://site.example",
])("rejects invalid origin %s", (host) => {
  const result = run(host);
  expect(result.status).not.toBe(0);
  expect(result.stdout).toBe("");
});

it("fails closed on mixed headers, missing links or symlinked chunks", () => {
  writeFileSync(join(site, "index.html"), html.replace("go()", "changed()"));
  expect(run().stderr).toContain("matching headers");
  writeFileSync(join(site, "index.html"), html);
  rmSync(site + css);
  expect(run().stderr).toContain("Missing Website entry asset");
  symlinkSync(join(site, "index.html"), site + css);
  expect(run().stderr).toContain("Invalid static file");
});

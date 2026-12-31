/// <reference types="bun" />
// From web/ after build:spa, write outside the public tree:
// bun --no-env-file scripts/spa/edge/pins.ts https://release.example > /tmp/release.json
import { createHash } from "node:crypto";
import { lstatSync, readFileSync, readdirSync } from "node:fs";
import { policyConnectSources } from "../../../src/lib/http/content-security-policy.ts";
import { publicTypes } from "./public-files.ts";
import { staticShell } from "../headers.ts";
import { createDashboardEdge, type WebsiteRelease } from "./handler.ts";

export function pinWebsite(origin: string): WebsiteRelease {
  if (!/^https:\/\/[a-z0-9.-]+\/?$/i.test(origin))
    throw new Error("Expected one HTTPS Website origin");

  const client = "dist/spa/client";
  for (const dir of ["dist", "dist/spa", client, client + "/assets"]) {
    if (!lstatSync(dir).isDirectory())
      throw new Error("Expected a public build directory");
  }

  function read(path: string) {
    const file = client + path;
    const stat = lstatSync(file);
    if (!stat.isFile() || stat.size < 1 || stat.size > 4 * 1024 * 1024)
      throw new Error("Invalid static file");
    return readFileSync(file);
  }

  function pin(bytes: Buffer) {
    return {
      bytes: bytes.length,
      sha256: createHash("sha256").update(bytes).digest("hex"),
    };
  }

  const index = read("/index.html");
  const html = index.toString("utf8");
  const headers = read("/_headers").toString("utf8");
  // The build can choose these values. Everything else has to match exactly.
  const transport = /^ {2}Strict-Transport-Security: (.+)$/m.exec(headers)?.[1];
  const checked = staticShell(html, transport, policyConnectSources(headers));
  if (checked.html !== html || checked.rules !== headers)
    throw new Error(
      "Publish the anonymous shell and matching headers from one build"
    );

  const assets: Record<string, ReturnType<typeof pin>> = {};
  for (const name of readdirSync(client + "/assets").sort()) {
    if (!/^[\w.-]+-[\w-]{8}\.(?:js|css|wasm)$/.test(name)) continue;
    const path = "/assets/" + name;
    assets[path] = pin(read(path));
  }

  const publicFiles: Record<string, ReturnType<typeof pin>> = {};
  for (const dir of ["", "/assets", "/icons", "/landing"]) {
    const folder = client + dir;
    const stat = lstatSync(folder, { throwIfNoEntry: false });
    if (!stat) continue;
    if (!stat.isDirectory()) throw new Error("Expected a public directory");
    for (const name of readdirSync(folder).sort()) {
      const path = dir + "/" + name;
      if (publicTypes(path)) publicFiles[path] = pin(read(path));
    }
  }

  let script = false;
  let missing = false;
  new HTMLRewriter()
    .on("script[src], link[rel=modulepreload], link[rel=stylesheet]", {
      element(el) {
        const path = el.getAttribute("src") ?? el.getAttribute("href");
        if (!path || !Object.hasOwn(assets, path)) missing = true;
        if (el.tagName === "script" && path?.endsWith(".js")) script = true;
      },
    })
    .transform(html);
  if (!script || missing) throw new Error("Missing Website entry asset");

  const current: WebsiteRelease = {
    origin: new URL(origin).origin,
    headers,
    shell: pin(index),
    assets,
    publicFiles,
  };
  // Reuse the edge's deployment checks without issuing any requests.
  const offline = async (): Promise<never> => {
    throw new Error("Offline build");
  };
  createDashboardEdge({
    current,
    appOrigin: "https://app.invalid",
    website: offline,
    backend: offline,
  });
  return current;
}

if (import.meta.main) {
  const [origin, ...extra] = process.argv.slice(2);
  if (!origin || extra.length)
    throw new Error("Expected one HTTPS Website origin");
  console.log(JSON.stringify(pinWebsite(origin)));
}

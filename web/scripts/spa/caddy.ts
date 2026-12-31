// Build the Caddy allowlist from the same verified release as the preview.
import { copyFileSync, mkdirSync, writeFileSync } from "node:fs";
import { dirname } from "node:path";
import { MAP_TILES } from "../../src/lib/http/content-security-policy.ts";
import { pinWebsite } from "./edge/pins.ts";
import { pageRoutes } from "./pages.ts";

const release = pinWebsite("https://website.invalid");
const output = "dist/caddy";
const publicFiles = Object.keys(release.publicFiles ?? {});
function publish(path: string, directory: string) {
  const target = output + directory + path;
  mkdirSync(dirname(target), { recursive: true });
  copyFileSync("dist/spa/client" + path, target);
}
publish("/index.html", "/site");
for (const path of Object.keys(release.assets)) publish(path, "");
for (const path of publicFiles) publish(path, "/site");

const headers = release.headers
  .trim()
  .split("\n")
  .slice(1)
  .map((line) => {
    const colon = line.indexOf(":");
    const name = line.slice(0, colon).trim();
    let value = line.slice(colon + 1).trim();
    // One image serves many hosts, so Caddy reads these settings when it
    // starts. start.sh checks them first.
    if (name === "Strict-Transport-Security")
      value = `{$KAMILLE_HSTS:${value}}`;
    value = value.replace(
      /connect-src [^;]+/,
      `connect-src 'self' ${MAP_TILES} {$KAMILLE_STORAGE_ORIGIN:https:}`
    );
    return `header ${name} "${value}"`;
  });

// Match the original escaped URI. Exercise names may contain an encoded
// slash, but an encoded separator must not turn an unknown path into a page.
const uuid = "[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}";
const pages = new Set<string>();
for (const path of pageRoutes()) {
  const parameter =
    path.startsWith("/u/") || path.endsWith("/$name")
      ? "[^/?]+"
      : path.startsWith("/dashboard/music/playlists/")
        ? "[a-zA-Z0-9_-]+"
        : uuid;
  pages.add(path.replace(/\$\w+/, parameter));
}

writeFileSync(
  output + "/spa.caddy",
  `(security) {
${headers.join("\n")}
}
(pages) {
@page {
  method GET HEAD
  expression \`{orig_uri}.matches('^(/|(${[...pages].sort().join("|")})/?)([?].*)?$')\`
}
@public {
  method GET HEAD
  path ${publicFiles.join(" ")}
}
}
`
);

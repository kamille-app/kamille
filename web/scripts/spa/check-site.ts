// Check the files of a finished split-origin site before publishing it.
// From web/: bun --no-env-file scripts/spa/check-site.ts [directory]
import { globSync, readdirSync } from "node:fs";
import { join, relative, resolve, sep } from "node:path";
import { publicTypes } from "./edge/public-files.ts";

const web = resolve(import.meta.dirname, "../..");
const site = resolve(process.argv[2] ?? join(web, "dist/spa/client"));
const declared = new Set([
  "/dependencies.txt",
  ...globSync("**/*.*", { cwd: join(web, "public") }).map(
    (file) => "/" + file.split(sep).join("/")
  ),
]);
const required = ["/index.html", "/_headers", "/_redirects", ...declared];

const files = new Set<string>();
const unexpected: string[] = [];
for (const entry of readdirSync(site, {
  recursive: true,
  withFileTypes: true,
})) {
  if (entry.isDirectory()) continue;
  const file = relative(site, join(entry.parentPath, entry.name));
  const path = "/" + file.split(sep).join("/");
  files.add(path);
  const allowed =
    ["/index.html", "/_headers", "/_redirects"].includes(path) ||
    /^\/assets\/[\w.-]+-[\w-]{8}\.(?:js|css|wasm)$/.test(path) ||
    (declared.has(path) && publicTypes(path));
  // A link is never a finished static file.
  if (!entry.isFile() || !allowed) unexpected.push(path);
}
const missing = required.filter((path) => !files.has(path));
if (unexpected.length || missing.length)
  throw new Error(
    `Unexpected files: ${unexpected.join(", ") || "none"}. ` +
      `Missing files: ${missing.join(", ") || "none"}.`
  );
console.log(`Static site has only the ${files.size} expected files.`);

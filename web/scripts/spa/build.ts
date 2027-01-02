import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { resolve } from "node:path";
import { dependencyNotices } from "./dependencies.ts";
import { connectSources } from "../../src/lib/http/content-security-policy.ts";
import { hsts, staticShell } from "./headers.ts";
import { landingFilesOnLandingPage } from "./landing-files.ts";
import { pageRoutes } from "./pages.ts";
import { redirectRules, siteOrigins } from "./redirects.ts";

const root = resolve(import.meta.dirname, "../..");
const output = resolve(root, "dist/spa/client");
const { api, admin, storage } = siteOrigins(process.env);
const transport = hsts(process.env.VITE_KAMILLE_HSTS);
const connect = connectSources(storage, api);
mkdirSync(resolve(root, "dist/spa"), { recursive: true });

// Start reads the root .env files even with Vite's envDir disabled. Give
// it a clean project root, including a private copy of the generated tree.
const stage = mkdtempSync(resolve(root, "dist/.spa-build-"));
try {
  for (const input of [
    "package.json",
    "tsconfig.json",
    "vite.config.ts",
    "src",
    "public",
  ]) {
    cpSync(resolve(root, input), resolve(stage, input), { recursive: true });
  }

  const build = Bun.spawnSync(
    [
      process.execPath,
      "--no-env-file",
      resolve(root, "node_modules/.bin/vite"),
      "build",
    ],
    {
      cwd: stage,
      stdout: "inherit",
      stderr: "inherit",
      env: {
        PATH: process.env.PATH,
        NODE_ENV: "production",
        VITE_KAMILLE_LEGACY_MCP: process.env.VITE_KAMILLE_LEGACY_MCP ?? "",
        VITE_KAMILLE_API_ORIGIN: process.env.VITE_KAMILLE_API_ORIGIN ?? "",
        VITE_KAMILLE_REVISION: process.env.VITE_KAMILLE_REVISION ?? "",
        VITE_KAMILLE_SOURCE_URL: process.env.VITE_KAMILLE_SOURCE_URL ?? "",
      },
    }
  );
  if (!build.success) {
    throw new Error("SPA build failed");
  }

  const client = resolve(stage, "dist/spa/client");
  const inventory = resolve(client, "dependencies.json");
  const notices = dependencyNotices(
    root,
    readFileSync(inventory, "utf8"),
    readFileSync(resolve(stage, "src/styles/app.css"), "utf8")
  );
  rmSync(inventory);
  writeFileSync(resolve(client, "dependencies.txt"), notices);
  const shell = readFileSync(resolve(client, "index.html"), "utf8");
  if (!shell.includes('type="module"') || !shell.includes("__root__")) {
    throw new Error("Missing TanStack Start SPA entry");
  }
  const { html, rules } = staticShell(
    landingFilesOnLandingPage(shell),
    transport,
    connect
  );
  writeFileSync(resolve(client, "index.html"), html);
  writeFileSync(resolve(client, "_headers"), rules);
  // A single-origin proxy routes API requests itself.
  if (api)
    writeFileSync(
      resolve(client, "_redirects"),
      redirectRules({ api, admin }, pageRoutes(root))
    );
  rmSync(output, { recursive: true, force: true });
  renameSync(client, output);
  console.log("Static website ready in dist/spa/client");
} finally {
  rmSync(stage, { recursive: true, force: true });
}

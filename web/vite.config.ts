/// <reference types="vitest/config" />
import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import viteReact from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { sourceCodeUrl } from "./src/lib/source-code-url.ts";

// ArkType normally probes CSP with new Function() before the first schema.
// Skip the probe in the browser. Keep validation lazy and CSP strict.
const jitlessValidation: Plugin = {
  name: "kamille-jitless-validation",
  applyToEnvironment: (environment) => environment.name === "client",
  transform: {
    filter: { id: /\/src\/lib\/validation\/index\.ts$/ },
    handler(code) {
      return `import { configure } from "arktype/config";
configure({ jitless: true });
${code}`;
    },
  },
};

const VENDOR_UI_MODULE =
  /node_modules\/@radix-ui\/react-(?:dialog|dropdown-menu|tabs|avatar|label|slot|separator|switch)\//;
// These run on both public and signed-in pages. Share their small modules
// without grouping the dashboard shell into the first visit.
const VENDOR_TANSTACK_MODULE =
  /node_modules\/@tanstack\/(?:react-router|router-core|react-query|query-core)\//;
const SITE_CONTROLS_MODULE =
  /src\/(?:lib\/auth\/use-auth|components\/(?:theme\/theme-toggle|ui\/(?:avatar|button|dialog|input|dropdown-menu|separator)))\.tsx$/;
const VENDOR_ANIMATIONS_MODULE = /node_modules\/motion\//;
const VENDOR_ICONS_MODULE = /node_modules\/lucide-react\//;

// The generic Start hydration runtime is expected in the shell. Only a
// compiled server function caller imports the RPC entry point.
const noServerFunctions: Plugin = {
  name: "kamille-spa-no-server-functions",
  enforce: "pre",
  resolveId(source, importer) {
    if (source === "@tanstack/react-start/client-rpc") {
      this.error(`SPA imports a Start server function in ${importer}`);
    }
  },
  configureServer(server) {
    server.middlewares.use("/_serverFn", (_request, response) => {
      response.statusCode = 404;
      response.end();
    });
  },
};

// Keep the browser on one origin, including OAuth redirects and MCP
// discovery. /oauth/consent is a page. Vite matches the query string too.
const rust = "http://127.0.0.1:8080";
const proxy = {
  "^/(?:api|mcp|\\.well-known|healthz|readyz)(?:/|\\?|$)": rust,
  "^/oauth/(?:authorize|register|revoke|token)(?:/|\\?|$)": rust,
};

const apiOrigin = process.env.VITE_KAMILLE_API_ORIGIN;
if (
  apiOrigin &&
  (!apiOrigin.startsWith("https://") || new URL(apiOrigin).origin !== apiOrigin)
)
  throw new Error(
    "VITE_KAMILLE_API_ORIGIN must be an HTTPS origin without a path"
  );

export default defineConfig({
  envDir: false,
  server: {
    // The Rust listener checks this exact browser origin for local writes.
    host: "127.0.0.1",
    port: 58081,
    strictPort: true,
    allowedHosts: [".trycloudflare.com"],
    proxy,
  },
  plugins: [
    tailwindcss(),
    tanstackStart({
      // Start appends .html and prerenders only the anonymous shell.
      spa: { enabled: true, prerender: { outputPath: "/index" } },
      prerender: { autoStaticPathsDiscovery: false },
      router: { routeFileIgnorePattern: "\\.test\\.tsx?$" },
    }),
    viteReact(),
    jitlessValidation,
    noServerFunctions,
  ],
  define: {
    global: "globalThis",
    "import.meta.env.KAMILLE_SOURCE_URL": JSON.stringify(
      sourceCodeUrl(process.env.VITE_KAMILLE_REVISION)
    ),
  },
  resolve: { tsconfigPaths: true, dedupe: ["react", "react-dom"] },
  build: { outDir: "dist/spa" },
  environments: {
    client: {
      build: {
        // The SPA build converts this client-only module inventory to public notices.
        license: { fileName: "dependencies.json" },
        rolldownOptions: {
          output: {
            codeSplitting: {
              groups: [
                { name: "vendor-ui", test: VENDOR_UI_MODULE },
                { name: "vendor-animations", test: VENDOR_ANIMATIONS_MODULE },
                { name: "vendor-icons", test: VENDOR_ICONS_MODULE },
                { name: "vendor-tanstack", test: VENDOR_TANSTACK_MODULE },
                { name: "site-controls", test: SITE_CONTROLS_MODULE },
              ],
            },
          },
        },
      },
    },
  },
  test: {
    environment: "jsdom",
    globals: true,
    coverage: { provider: "istanbul", reportsDirectory: "coverage/vitest" },
    setupFiles: ["./src/test/setup.ts"],
    include: ["src/**/*.{test,spec}.{ts,tsx}", "scripts/**/*.test.ts"],
  },
});

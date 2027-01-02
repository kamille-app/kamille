/// <reference types="vitest/config" />
import tailwindcss from "@tailwindcss/vite";
import { tanstackStart } from "@tanstack/react-start/plugin/vite";
import viteReact from "@vitejs/plugin-react";
import { defineConfig, type Plugin } from "vite";
import { httpsOrigin } from "./src/lib/https-origin.ts";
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

// React and the router change less often than Kamille, so their own files stay
// cached across releases.
const VENDOR_REACT_MODULE = /node_modules\/(?:react|react-dom|scheduler)\//;
const VENDOR_TANSTACK_MODULE =
  /node_modules\/@tanstack\/(?:react-router|router-core|react-query|query-core)\//;
// Every page has these. Keep out what opens a menu or a dialog: public pages
// load that on demand, and one import here brings it back to each first visit.
const SITE_CONTROLS_MODULE =
  /src\/(?:lib\/auth\/use-auth|components\/(?:theme\/theme-button|ui\/(?:button|input)))\.tsx$/;
// Small parts that most Radix controls share. Without their own file, a page
// with only a switch loads the whole menu library.
const VENDOR_CONTROLS_MODULE =
  /node_modules\/@radix-ui\/react-(?:context|id|presence|primitive|use-[a-z-]+)\//;
const VENDOR_DIALOG_MODULE = /node_modules\/@radix-ui\/react-dialog\//;
const VENDOR_MENU_MODULE =
  /node_modules\/@radix-ui\/react-(?:dropdown-menu|popper)\//;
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
// scripts/dev.sh starts Rust on a free port and names it here.
const rust = process.env.KAMILLE_DEV_API ?? "http://127.0.0.1:8080";
const proxy = {
  "^/(?:api|mcp|\\.well-known|healthz|readyz)(?:/|\\?|$)": rust,
  "^/oauth/(?:authorize|register|revoke|token)(?:/|\\?|$)": rust,
};

httpsOrigin("VITE_KAMILLE_API_ORIGIN", process.env.VITE_KAMILLE_API_ORIGIN);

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
      sourceCodeUrl(
        process.env.VITE_KAMILLE_REVISION,
        process.env.VITE_KAMILLE_SOURCE_URL
      )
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
            // A group divided by page adds "~page~page" to its name. The
            // servers cache only names of letters, digits, dots and dashes.
            chunkFileNames: ({ name }) =>
              `assets/${name.split("~")[0]}-[hash].js`,
            codeSplitting: {
              groups: [
                { name: "vendor-react", test: VENDOR_REACT_MODULE },
                { name: "vendor-tanstack", test: VENDOR_TANSTACK_MODULE },
                { name: "site-controls", test: SITE_CONTROLS_MODULE },
                { name: "vendor-controls", test: VENDOR_CONTROLS_MODULE },
                { name: "vendor-dialog", test: VENDOR_DIALOG_MODULE },
                { name: "vendor-menu", test: VENDOR_MENU_MODULE },
                // One file for each set of pages that shares icons, not one
                // file for each icon or every icon on every page.
                {
                  name: "vendor-icons",
                  test: VENDOR_ICONS_MODULE,
                  entriesAware: true,
                  entriesAwareMergeThreshold: 2048,
                },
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
    // A minute, not Vitest's 5 seconds (10 for a hook), which are elapsed time.
    // Rendering a whole page and typing into it takes up to 5 seconds alone and
    // many times that beside other builds. A test that never ends still fails.
    testTimeout: 60_000,
    hookTimeout: 60_000,
    include: ["src/**/*.{test,spec}.{ts,tsx}", "scripts/**/*.test.ts"],
  },
});

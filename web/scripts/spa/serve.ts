/** Local static preview, also used by the browser suite with a pinned snapshot. */
import { dirname, join } from "node:path";
import { createDashboardEdge, type WebsiteRelease } from "./edge/handler.ts";
import { pinWebsite } from "./edge/pins.ts";

const [pins, port = "58081", apiPort = "8080"] = process.argv.slice(2);
const root = pins ? dirname(pins) : process.cwd();
const current: WebsiteRelease = pins
  ? await Bun.file(pins).json()
  : pinWebsite("https://website.invalid");
const local = `http://127.0.0.1:${Number(port)}`;
const api = `http://127.0.0.1:${Number(apiPort)}`;
const debugOrigin = "http://127.0.0.1:58081";
const edge = createDashboardEdge({
  current,
  appOrigin: local,
  website: async (url) => {
    const path = new URL(url).pathname;
    const file = Bun.file(join(root, "dist/spa/client", path));
    return new Response(file, { headers: { "content-type": file.type } });
  },
  backend: async (request) => {
    const { pathname, search } = new URL(request.url);
    const headers = new Headers(request.headers);
    headers.delete("host");
    headers.delete("connection");
    headers.delete("transfer-encoding");
    headers.set("accept-encoding", "identity");
    // Only the exact local origin is equivalent when using --random-port.
    if (headers.get("origin") === local) headers.set("origin", debugOrigin);
    return fetch(api + pathname + search, {
      method: request.method,
      headers,
      body: request.body,
      redirect: "manual",
      proxy: "",
    }).catch(() => new Response(null, { status: 502 }));
  },
});

Bun.serve({
  port: Number(port),
  hostname: "127.0.0.1",
  fetch(request) {
    return edge(request);
  },
});
console.log("Listening", local);

# Building and serving the Kamille SPA

TanStack Start builds an anonymous HTML shell and static files. The browser
calls the [Rust API](../api/README.md) on the same origin. Keep database URLs,
signing keys and provider credentials out of the frontend environment and files.

## Local development

Run `bash scripts/dev.sh` from the repository root. It starts
[Vite](../web/vite.config.ts), the API and a local database. See the
[development guide](development.md).

To start only Vite, with an API that you run yourself:

```sh
cd web
bun install --frozen-lockfile
bun run dev
```

Vite expects a debug API on `127.0.0.1:8080` with `KAMILLE_LOCAL_HTTP=1`. Set
`KAMILLE_DEV_API`, for example to `http://127.0.0.1:8090`, if it listens on
another port. Keep this listener on loopback. Leave the local HTTP flag unset
for deployed services.

Open **http://127.0.0.1:58081**. Vite and the API use that exact browser
origin for local writes. Vite proxies API and protocol routes to Rust.
Use `/readyz` to check backend readiness.

## Build and test

Run these commands in `web/`. The browser check needs Playwright Chromium.

```sh
bunx playwright-core install chromium
bun run build:spa
bun run test:spa
bun run test scripts/spa
```

The [build script](../web/scripts/spa/build.ts) stages the client sources,
public files and config in a temporary root to isolate dotenv files. It
needs loopback for prerendering. Only the anonymous root shell is prerendered.
It is rendered at `/`, so the build [keeps the landing page's own
files](../web/scripts/spa/landing-files.ts) from loading on other pages.
Anything in it, including loader data, is public. The build rejects Start
RPC imports and removes the temporary build tree. Publish only
**`web/dist/spa/client`**.

To try the built files locally, stop Vite and run `bun run serve` in
`web/`. The [preview](../web/scripts/spa/serve.ts) serves the pinned files on
the same local port and forwards backend requests to Rust on port 8080.
Restart the preview after rebuilding.

The [Chromium check](../web/scripts/spa/smoke.ts) uses the generated headers
and synthetic HTTP responses for public pages, missing page files, password
reset, consent, profile lookup, logout, Books and live Fitness. Unexpected
traffic and CSP violations fail the check. This check cannot verify a deployed
site or live provider login.

It also limits the JavaScript that a first visit to the landing page, the
privacy page, the consent page and the dashboard downloads, and prints each
size. When a limit fails, look for a new import in the root layout or the page
and load it on demand. Raise the limit only for code that every visitor to
that page needs.

## Static security headers

[headers.ts](../web/scripts/spa/headers.ts) removes nonce attributes and
metadata, then hashes the final inline scripts for the content security
policy. Client validation runs in jitless mode. Keep `index.html`, `_headers`,
public files and chunks from the same build together. Minifying HTML,
injecting scripts or changing inline script text after hashing can break
startup. Apply the generated rules as response headers on every shell URL.
Serving `_headers` as text has no effect.

The policy can also name every host that the page connects to. The builder
knows the API and the [map tiles](../web/src/components/fitness/RouteMap.tsx),
but uploads go straight to the object storage in the API's `S3_ENDPOINT`. The
page learns that address only when a file is sent, so `connect-src` allows
any HTTPS host until you [name the storage origin](origins.md#storage-origin).
`img-src` always allows HTTPS, because artwork, activity photos and older
account pictures can come from any host that a provider names. Everything
else is limited to the site itself.

## Static site for a separate API

A static host that supports `_headers` and `_redirects` files can serve the
site without a proxy when the [API has its own origin](origins.md#static-site-with-a-separate-api).
Set the API origin when building in `web/`, then publish `dist/spa/client`.

```sh
VITE_KAMILLE_API_ORIGIN=https://api.example.com bun run build:spa
bun --no-env-file scripts/spa/check-site.ts
```

[Dockerfile.site](../web/Dockerfile.site) runs the same build. Its final image
contains only the finished files in **`/dist`** and cannot run as a container.
Static hosts commonly look for a folder named `dist`. From the repository
root, copy the files to `out/dist` with

```sh
docker build -f web/Dockerfile.site \
  --build-arg VITE_KAMILLE_API_ORIGIN=https://api.example.com \
  --output type=local,dest=out web
```

| Build variable | Purpose |
| --- | --- |
| `VITE_KAMILLE_API_ORIGIN` | API origin. Required for `_redirects` and `Dockerfile.site` |
| `VITE_KAMILLE_ADMIN_ORIGIN` | Optional. Origin of a separate admin site that receives `/dashboard/admin` links |
| `VITE_KAMILLE_HSTS` | Optional. `Strict-Transport-Security` value. The default `max-age=31536000` covers only the site's own host. To cover all subdomains and allow browser preload lists, use `max-age=31536000; includeSubDomains; preload` |
| `VITE_KAMILLE_LEGACY_MCP` | Optional. Set to `1` for [MCP reconnect guidance](origins.md#migrating-an-existing-mcp-endpoint) |
| `VITE_KAMILLE_REVISION` | Optional. Full Git commit for the **Source code** link |
| `VITE_KAMILLE_SOURCE_URL` | Optional. Public HTTPS address of the source of a modified version. The **Source code** link opens it instead |
| `VITE_KAMILLE_STORAGE_ORIGIN` | Optional. [Storage origin](origins.md#storage-origin). Limits connections to the hosts the page needs |

All origins must use HTTPS without a path, trailing slash or credentials. An
invalid value fails the build. Set the same variables for `bun run test:spa`.

- `_headers` sets the [security headers](#static-security-headers) on every
  response.
- `_redirects` sends API, discovery, MCP and OAuth requests to the API and
  serves the shell for browser pages. The first matching rule wins. The
  [generator](../web/scripts/spa/redirects.ts) reads the page routes from
  `src/routes`, so new pages need no extra rule. A build without
  `VITE_KAMILLE_API_ORIGIN` has no `_redirects` file.

## Tabs from an older build

A static host usually serves only the files of the newest build. A tab opened
before a release then gets a 404 for a page it has not loaded yet. When such a
missing script or stylesheet would replace the page with an error, the
[site](../web/src/lib/stale-chunks.ts) reloads once at the address the person
was opening, which fetches the new build.

It shows the error instead when the browser is offline, when session storage
is unavailable or when it already reloaded for this reason in the last five
minutes. API errors never cause a reload. Neither do files that load after
the page, such as the map or the upload code, so that a reload cannot discard
what someone is typing. Those features fail until the person reloads the page.
The search window and the goals and streak sheets say so in a short message.
The sign-in dialogs and the theme menu of public pages are an exception. They
load with the first press, when no form is open yet, so a missing file reloads
the page. Without a connection a press only says that one is needed. Keeping the chunks of earlier builds avoids both cases.

The reload needs a 404 for a missing chunk and a shell that is not cached.
It is part of the bundled scripts and needs no change to the content security
policy.

## Same-origin routing

Use [the local smoke adapter](../web/scripts/spa/edge/handler.ts) as a
reference for the following rules.

- Forward `/api` and descendants, `/mcp`, `/.well-known/*`, `/readyz` and the
  OAuth authorize, register, token and revoke paths to Rust. `/readyz` is the
  only health check that the API serves; `/healthz` answers 404.
  Preserve the request method, path, query, body, cookies and authorization,
  and the response status, redirects and cache headers. Never replay a failed
  write automatically.
- Serve the shell for GET and HEAD requests to recognized browser pages,
  including `/oauth/consent`, dashboard links and profiles. Preserve the
  browser URL and query. Use the generated security headers and
  `Cache-Control: private, no-store`. Profile content needs JavaScript.
- Serve fingerprinted assets with long-lived immutable caching and revalidate
  unversioned public files. Keep previously published chunks available for
  browser tabs that still use them. Without them, those tabs
  [reload](#tabs-from-an-older-build).
- Reject `/_serverFn` and descendants with 404. Forward unknown routes to Rust.
  Missing assets and API errors must never return the shell.

# Public origin

Set `KAMILLE_PUBLIC_ORIGIN` to the URL people use to open Kamille. Keep it
identical across API and worker processes and restart them after a change.
This setting controls browser writes, dashboard bootstrap checks, cookie
security, account links, mobile links, notifications, provider callbacks and
MCP discovery. The service ignores request host and forwarding headers when
building these URLs.

## HTTPS

For example, set `KAMILLE_PUBLIC_ORIGIN=https://journal.example.org`.
Use `KAMILLE_LOCAL_HTTP=0` or leave it unset. Use a lowercase ASCII host
with an optional non-default port. A single trailing slash is accepted. Paths, queries,
fragments, credentials, wildcards and multiple origins fail startup.
A release build of the API refuses to start without an explicit
`KAMILLE_PUBLIC_ORIGIN`. The Rust API ignores `BETTER_AUTH_URL` and
`VITE_BASE_URL`.

For a single origin, terminate TLS at a proxy that serves the SPA and forwards API traffic on
that same origin. Reject unexpected hostnames at the proxy and keep the API
port private. Browser writes must send the matching Origin header. Session,
signup proof and OAuth state cookies are host-only and secure over HTTPS.
With Compose, also [name your TLS proxy](self-hosting.md#behind-a-tls-proxy)
so that limits count each visitor separately. Without Compose, set
`KAMILLE_API_TRUSTED_PROXIES` on the API to the CIDR range of the proxy that
connects to it, for example `192.0.2.7/32`, and have that proxy replace
`X-Real-IP` with the visitor's address. Separate several ranges with commas.

Register the exact callback URL with each enabled OAuth provider. For
example, Spotify uses
`https://journal.example.org/api/integrations/spotify/callback`. The
[integration guide](integrations.md) lists the callback, scopes and webhook of
every service. [AI assistants](assistants.md) connect to
`https://journal.example.org/mcp`. Check the issuer and resource in the two
discovery responses after changing hosts.

```sh
curl -fsS "$KAMILLE_PUBLIC_ORIGIN/.well-known/oauth-authorization-server"
curl -fsS "$KAMILLE_PUBLIC_ORIGIN/.well-known/oauth-protected-resource/mcp"
```

## Static site with a separate API

Keep the public origin on the SPA, for example `https://journal.example.org`.
Set `KAMILLE_API_ORIGIN=https://api.example.org` on the API (with Compose, in
`.env.integrations`) and
`VITE_KAMILLE_API_ORIGIN=https://api.example.org` when building and testing
the SPA. Use HTTPS hosts on the same site, without trailing slashes. Leave
both settings unset for a single origin.

The API accepts credentialed browser requests from the exact public origin.
Session cookies stay on the API host. Users sign in again after changing
hosts. Point MCP clients, mobile clients, webhooks and discovery checks
directly at the API origin. Account verification and reset emails link to
the API, which redirects back to the SPA.

Keep registered integration callbacks on the public origin and redirect
`/api/integrations/*` to the same path on the API, preserving query
parameters. Serve SPA pages including `/oauth/consent` on the public host.
Test deep links, callbacks and the signed-out dashboard before switching
traffic. Never put credentials into the SPA build environment.
[Build the static site](spa-build.md#static-site-for-a-separate-api) with the
redirects and page rules for this setup included.

### Migrating an existing MCP endpoint

Only when the same MCP server is also reachable at the original public
HTTPS origin, set `KAMILLE_LEGACY_MCP=1` on the API (with Compose, in
`.env.integrations`) to recognize that
origin's exact `/mcp` resource and return its issuer during consent.
The old authorization endpoint must supply the original resource URL when
the client omits it, and leave it alone when the client sends one, because
a repeated parameter is refused. Keep discovery, bearer challenges and token
requests on the matching host. Set `VITE_KAMILLE_LEGACY_MCP=1` when
building the SPA to show reconnect guidance to existing connector users.
Remove both settings after retiring the old endpoint.

## Storage origin

Browsers send uploads directly to object storage. Name its origin, and the
[content security policy](spa-build.md#static-security-headers) lets pages
connect only to the site, the API, the map tiles and that origin. Without the
setting any HTTPS host is allowed, so nothing changes until you set it.

- For a static site, set `VITE_KAMILLE_STORAGE_ORIGIN` when building. Use the
  origin of the API's `S3_ENDPOINT`, for example
  `https://storage.example.org`.
- For Compose, set `KAMILLE_STORAGE_ORIGIN` in `.env` and run
  `docker compose up -d`. The bundled storage is served from the public
  origin, so use the value of `KAMILLE_PUBLIC_ORIGIN`. With your own storage
  service, use the origin of its `S3_ENDPOINT`. The web container does not
  start with a value in another form, such as one with a path.

Upload a picture afterwards. If the browser console reports a refused
connection, the setting does not match the storage. Change both together
when you move to another storage host.

## Email and privacy contacts

Leave `EMAIL_DELIVERY=off` for local use. It disables all external email,
including messages to addresses in `EMAIL_ALLOWLIST`. Omitting the mode never
enables delivery. The standalone workers require the mode to be set.

- `EMAIL_DELIVERY=allowlist` permits only recipients named in the comma-separated
  `EMAIL_ALLOWLIST`. Entries can be individual addresses or domains such as
  `@example.org`. An empty list permits nobody.
- `EMAIL_DELIVERY=live` permits delivery to all eligible recipients.

Both outbound modes require an explicit `KAMILLE_PUBLIC_ORIGIN`, your own
`EMAIL_FROM` address, `CLOUDFLARE_ACCOUNT_ID` and `CLOUDFLARE_EMAIL_API_TOKEN`.
Use a sender authorized for your Cloudflare account, for example
`Journal <mail@journal.example.org>`. Reserved test domains never receive
email. Set the delivery mode and origin in the main Compose `.env` and the
sender, token, account ID and optional allowlist in `.env.integrations`.
Recreate the API service after changing settings. Verify account links on
your own domain with an allowlisted inbox before enabling live delivery.

Mail is sent only by a process that checked these settings when it started.
The API then logs `outgoing mail: on` or `outgoing mail: off`.

Only `https://kamille.app` uses the hosted privacy mailbox. On other
origins, the [About response](api-v1/settings.md#about) returns a null
`contactEmail` and deletion confirmations refer to the server administrator.

## Local Compose

The following API settings allow a release build inside the private Compose
network to serve the loopback site.

```dotenv
KAMILLE_API_BIND=0.0.0.0
KAMILLE_LOCAL_HTTP=1
KAMILLE_PUBLIC_ORIGIN=http://localhost:8080
EMAIL_DELIVERY=off
```

Current versions do not need `KAMILLE_API_MODE`, but setting it to `public`
is harmless and required for older images.

Publish only the web entry point on `127.0.0.1:8080`. Never expose the
raw API or publish HTTP on a LAN interface. Local cookies lack the Secure
attribute. The two allowed browser origins are exactly `http://localhost:8080`
and `http://127.0.0.1:8080`. Either can be the configured origin. Use the
configured name consistently because the browser keeps separate cookies
for each host and all generated links return to the configured one.

Local HTTP fails startup with edge secrets, trusted proxy ranges, Cloudflare
proxy ranges or `RAILWAY_ENVIRONMENT_ID`. Leave these variables unset.
Compose sets the trusted proxy range itself, and only when local HTTP is off.
The Compose mode does not log mail proofs or reset links. The separate
[Vite development setup](../api/README.md#running-the-listener) uses a
debug API on `127.0.0.1` with `KAMILLE_LOCAL_HTTP=1` and no explicit
public origin. Only that setup accepts `http://127.0.0.1:58081` and logs
synthetic messages for reserved test domains.

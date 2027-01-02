# Kamille API

The [Axum router](server/src/public/mod.rs) handles requests from the
[static SPA](../docs/spa-build.md) and mobile clients, plus OAuth, MCP
and provider callbacks. There is one API mode. `KAMILLE_API_MODE` is no longer
needed. The API still accepts `public` and refuses to start with any other
value, including the removed `private` mode.

For a full installation use the [standalone configuration](../docs/rust-jobs.md#standalone-deployment).
The API runs the scheduler, Redis consumers and database work queues.

## Crates

- [server](server) is the `kamille-api` package: the router, the workers and
  the features that have not moved to their crate yet.
- [crates](crates) has one crate for each feature. [music](crates/music) has all of
  its code there, and the others get theirs part by part.
- [crates/shared](crates/shared) holds pure types and helpers that every
  feature uses, such as IDs, cursors, text and dates.
- [crates/platform](crates/platform) holds the plumbing that needs a framework
  or the database, such as pool checks, request input and HTTP replies. It also has the
  site's origins, the encryption of stored provider tokens, and what many features
  read: the time zone, the settings and the connected services of an account. Files,
  pictures, posters and the catalogue of books and films are there too.

In the crate of a feature, `src/core` holds types,
calculations and validation without Axum, SQLx, an HTTP client, the clock or
`kamille-platform`. `src/inbound` holds the handlers and jobs, `src/outbound`
the SQL and provider clients, and `src/service.rs` what the server calls. Nothing
else is in `src`.
[The parts of a feature crate](../docs/architecture.md#the-parts-of-a-feature-crate)
and [how to move a feature](../docs/architecture.md#how-to-move-a-feature) say more.
`python3 scripts/crate-layers.py` checks these rules, which crates may depend
on each other and which one owns a table. Every exception needs a reason in a
`layers.toml` beside the `Cargo.toml` of the crate, and goes away once unused.

## Local verification

From the repository root, use Bun with the locked project dependencies, Cargo,
PostgreSQL 16 (including server tools and contrib), Redis
server and CLI, Bash and OpenSSL. Run as an unprivileged user. Each
run takes free loopback ports and a temporary folder of its own, so several
checkouts can run these at the same time.

```sh
cargo test --locked --manifest-path api/Cargo.toml --workspace
bash api/parity/ci.sh --local
bash scripts/queue-maintenance.sh
```

The [HTTP rehearsal](parity/ci.sh) creates disposable PostgreSQL and Redis
instances and exercises the Rust API with synthetic accounts. It runs the
workers against an empty database clone and exercises a paused writer.
It tests restricted roles, session boundaries, write receipts
and readiness under missing or excessive grants. The [queue rehearsal](../scripts/queue-maintenance.sh)
also exercises migration recovery and queue scheduling. Keep real data
and provider credentials out of both. These checks leave live mail, APNs,
storage, provider callbacks and edge routing to separate
authorized verification.

## Migrations and database access

The [migrator](server/src/bin/kamille-migrate.rs) initializes an empty database and applies later SQLx revisions to that installation. Do not point it at a database with unrelated migration history.
Run from the repository root. Supply the schema owner's connection in
`KAMILLE_MIGRATION_DATABASE_URL` only for this process.

```sh
cargo run --locked --manifest-path api/Cargo.toml -p kamille-api --bin kamille-migrate
```

The migrator serializes deployments with an advisory lock and gives up after
`KAMILLE_MIGRATION_LOCK_SECONDS`, 60 by default. It applies
consecutive transactional [SQLx migrations](migrations) from 0001 and records
checksums in `public._sqlx_migrations`. It then synchronizes the
[exercise catalogue](../web/src/lib/fitness/catalog/exercises.json) and
writes only the exercises that differ.
For an installation whose logins exist, the image's
[migrate-deploy](../docs/self-hosting.md#update-the-database-before-a-deploy)
command also reapplies the grants below.
Never edit applied migrations or their recorded checksums.

As owner, review the grant scripts and apply them to the migrated database
with `psql -X -v ON_ERROR_STOP=1`. Give each service login a distinct password
and only the access below. Keep owner credentials out of the API, Website,
and image builds. Generate the two SQL scripts offline from the
repository root before reviewing them. Use an existing private output
directory and keep these files separate from the Website.

```sh
bun --no-env-file api/grants.ts > "$release_dir/reader.sql"
bun --no-env-file api/writer-grants.ts > "$release_dir/writer.sql"
```

| API variable                                             | Provisioning                                                                                                                                                                                                                     |
| -------------------------------------------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `DATABASE_URL`                                           | Apply the SQL from [grants.ts](grants.ts) for [reader.json](reader.json). Grant the login only `kamille_api_reader` and set `default_transaction_read_only=on`.                                                                  |
| `KAMILLE_API_WRITE_DATABASE_URL`                         | Apply the SQL from [writer-grants.ts](writer-grants.ts), create a login with only `kamille_api_writer`, then reapply to validate it. It can execute approved functions without table grants or access to internal claim helpers. |
| `KAMILLE_AUTH_DATABASE_URL`                              | Apply [auth.sql](grants/auth.sql) and give the identity login only the inherited `kamille_auth_service` role.                                                                                                                    |
| `KAMILLE_JOBS_DATABASE_URL`, `KAMILLE_PUSH_DATABASE_URL` | Apply [jobs.sql](grants/jobs.sql) with `jobs_role` and `push_role`. Both are needed even with APNs disabled. Use separate non-owner logins without role memberships.                                                                |

Reconcile grants whenever the manifests or schema change. Review obsolete
column privileges separately. Avoid monitoring roles, direct table access and
overlapping memberships even with `NOINHERIT`. The writer SQL fails if the
writer can call any function outside its list. The API check at startup and in
`/readyz` needs every function that the running version calls, but accepts
additional `kamille_api_` functions with the same owner, pinned search path and
grants. A deploy can therefore grant new functions before the previous version
stops. Versions without this rule reject extra functions, so drain them first.
Keep the previous grant set for rollback. The API never migrates at startup.

Budget up to three reader connections, five writer connections and five
identity connections per API process, plus the enabled worker
pools. `KAMILLE_API_WRITER_CONNECTIONS` changes the number of writer
connections, from 1 to 100. The reader uses read-only transactions, a two-second pool wait and
a 3.5-second statement timeout. Check pool waits under load.

## Running the listener

For development, [scripts/dev.sh](../docs/development.md) creates a local
database and starts the API and the web app. The rest of this section is for
running the API yourself.

Use an isolated local database with the reader, identity login and an
independent `BETTER_AUTH_SECRET` of at least 32 bytes in the API environment.
For a local browser session start a debug build from the repository root,
then follow the
[Vite instructions](../docs/spa-build.md#local-development) in a separate shell.

```sh
KAMILLE_API_BIND=127.0.0.1 PORT=8080 \
  KAMILLE_LOCAL_HTTP=1 EMAIL_DELIVERY=off \
  cargo run --locked --manifest-path api/Cargo.toml -p kamille-api --bin kamille-api
```

`KAMILLE_LOCAL_HTTP=1` without an explicit origin permits the Vite browser
origin `http://127.0.0.1:58081` on a debug public listener bound to
`127.0.0.1`. For HTTPS set `KAMILLE_PUBLIC_ORIGIN` to the site URL.
Use `KAMILLE_LOCAL_HTTP=0` or leave it unset for HTTPS. A release build
of the public API requires an explicit `KAMILLE_PUBLIC_ORIGIN`.
See [public origins](../docs/origins.md) for local Compose, HTTPS proxy
setup and OAuth callbacks.

- With [`KAMILLE_API_WRITER_PAUSED=1`](../docs/configuration.md#a-server-that-saves-nothing) the listener
  can serve sessions and reads. Business writes return 503. Recipes in the
  app have no photos and the app's social reads no pictures of people then, as
  their addresses cannot be signed.
  The feed, single posts, the posts of a profile and the comments on posts other
  than workouts return 503. Lists on the website that need pictures return 503
  too. Identity has its own connection. Creating an Inbox on first access may
  also need the writer. No background job runs. Without the writer URL and this
  setting the API does not start.
- Check `GET /readyz` on port 8080. It verifies reader and identity access
  and, when enabled, the writer and the health of the workers.
  All callers share one answer for two seconds, and only one check runs at a
  time. A check that takes over three seconds in total counts as not ready.
  PostgreSQL stops its statement shortly before, which frees the connection.
  Readiness alone cannot confirm job completion or provider delivery.
- Keep the existing signing secret across releases to preserve sessions and
  OAuth refresh grants. Sign-in uses email. Test verification, recovery,
  first-password setup for legacy accounts, password changes and logout
  with controlled accounts. Never log links, passwords, tokens or cookies.

## Request boundaries

The [route inventory](routes.json) lists every mounted method and path, with the
status that a signed-out caller gets while the database is unavailable. Add a
new route there. `public/inventory.rs` compares it with the router in both
directions, and `public/path_rules.rs` checks that every path a rule names is a
route. Check the handlers and HTTP tests for behavior. Mobile business
routes use the bearer identity independently of browser cookies. Test a
mismatched cookie, a cookie alone and a revoked token, including on retries.
For keyed writes keep the original idempotency key and payload. A conflicting
reuse must fail. Reconcile ambiguous results before resubmitting a mutation.

Rust handles `/mcp`, discovery under `/.well-known/`, OAuth authorization,
registration, exchange and revocation. The browser renders `/oauth/consent`
and calls `/api/oauth/consent`. An authorization request that repeats a
parameter is refused. The `request` in the GET answer is the request as Rust
checked it, and the page posts it back with the decision. Machine callbacks
verify their own credentials.
Keep the original path, query, method, body, authorization, origin, cookies,
streaming responses, redirects and cache headers intact at ingress.

Per process, the general business limits are 300 reads and 120 writes per
user per minute. The network limits are 60 signed-out requests and 300 session
lookups per minute per IPv4 address or IPv6 /64. Some endpoints have tighter
limits. Business JSON is bounded at 1 MiB, app writes also at 256,000 UTF-16
units and auth bodies at 64 KiB.

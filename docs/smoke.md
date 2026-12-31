# Trying the app in a real browser

The [smoke runner](../web/smoke/run.ts) builds the SPA and Rust API, starts
fresh local dependencies and exercises the app in Chromium. It exits nonzero
on failure and removes the scratch services and data on exit or Ctrl+C.
The first build can take several minutes. One flow watches an open page for
a full minute.

Keep the default two workers. More concurrent sign-ins can trigger the
local API's rate limit. The harness configures synthetic Spotify and Todoist
clients to exercise optional pages and leaves WHOOP unconfigured.

The runner requires macOS for network isolation and refuses to run in CI.
To work on the app, on macOS or Linux, use [scripts/dev.sh](development.md).
For a browser check with synthetic HTTP responses, see the
[SPA build guide](spa-build.md).

## First run

Install Bun, Node.js, Rust, PostgreSQL 16 and Redis. With Homebrew, run
`brew install postgresql@16 redis`. Neither service needs to be running.
Set `PG_BIN` to the directory containing `initdb`, `pg_ctl` and `psql` if
PostgreSQL lives outside Homebrew. Install MinIO with `brew install minio`
to include the profile photo metadata test.

From the repository root, prepare the dependencies before the offline build.

```sh
cargo fetch --locked --manifest-path api/Cargo.toml
cd web
bun install --frozen-lockfile
bunx playwright-core install chromium
bun run smoke
```

## Options

Run these from `web/`, for example `bun run smoke --random-port -t phone`.

| Option           | What it does                                                                                  |
| ---------------- | --------------------------------------------------------------------------------------------- |
| `-t "<text>"`    | Run matching flows                                                                            |
| `--no-build`     | Reuse `web/dist/spa/client` and the last smoke build in `api/target/smoke`                    |
| `--headed`       | Show Chromium                                                                                 |
| `--workers <n>`  | Run files in parallel. The default is two, the native limit for concurrent password checks    |
| `--serve`        | Print the local URL and scratch connection details, then wait for Ctrl+C                      |
| `--random-port`  | Choose a free browser port when port 58081 is busy                                            |
| `--app <folder>` | Test another checkout with its own dependencies. Accepts the checkout or its `web/` directory |

Logs and failure screenshots go in `web/coverage/smoke/<folder>/`.
Runs with `--random-port` add the process ID to the folder name. Rebuild
after changing the app or Rust code.

## What runs locally

- macOS enforces loopback-only networking for the build, servers, tests
  and Chromium. The runner checks that restriction on each run, passes an
  explicit environment and refuses local deployment env files.
- The Rust migrator initializes a temporary PostgreSQL cluster. Fixture setup
  uses the owner connection. Rust has separate reader, writer, auth, jobs
  and push roles. Redis and optional MinIO also use fresh local data.
- The debug API uses `KAMILLE_LOCAL_HTTP=1`. The browser normally opens
  `http://127.0.0.1:58081`. With `--random-port`, the proxy maps this run's
  browser origin to that address for Rust's origin checks.
- The [adapter](../web/scripts/spa/serve.ts) routes API requests to Rust on a separate
  loopback port and verifies a snapshot of the built SPA against its hashes.
  Every account gets the same shell. The bootstrap request supplies session
  data.
- The `queue-rehearsal` build runs with push and email delivery off. Rust logs
  sign-up codes for synthetic `@example.com` accounts in `server.log`. All
  browser profiles share a loopback address, so fixture setup clears the
  scratch IP quota between sign-ins. Password limits still apply.

## Adding a flow

Write a `web/smoke/*.smoke.ts` file using `flow()`. Give each flow its own
accounts and browser profile. Find controls by role and name, and wait
for visible changes. Use `flowLeftOut` with a reason for a missing local
dependency.

The layout tests open routes at 390 and 1280 pixels in light and dark themes.
They check for page errors, horizontal overflow, clipped button text and
control contrast. Add examples for parameterized routes in
[looks-pages.ts](../web/smoke/looks-pages.ts). Add separate interaction
tests for controls hidden behind clicks.

The recipe tests provide synthetic import responses in Playwright and save
through Rust. A separate request checks that Rust rejects a loopback recipe
URL. Remote downloads, HTML parsing and provider timeouts need separate tests.

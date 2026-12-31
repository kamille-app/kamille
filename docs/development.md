# Developing Kamille

One command runs the API and the web app on your machine, against a database
of its own. It works on macOS and Linux and does not need Docker.

## Start

Install [Rust](https://rustup.rs) (stable), a C compiler, [Bun](https://bun.sh),
PostgreSQL 16 and Redis.

| System | Database packages |
| --- | --- |
| macOS with Homebrew | `brew install postgresql@16 redis` |
| Ubuntu 24.04 | `sudo apt-get install postgresql-16 redis-server` |

You do not need to start PostgreSQL or Redis. If PostgreSQL 16 is somewhere
else, set `PG_BIN` to the folder that contains `initdb`. Then run this from
the repository root, not as root.

```sh
bash scripts/dev.sh
```

The first run downloads and compiles the dependencies, which takes several
minutes. Later runs start in about ten seconds. The script then prints the
address, **http://127.0.0.1:58081**.

To create an account, sign up with any address at `example.com`. No mail is
sent. Read the code from the API's log:

```sh
grep -o '[0-9]* is your Kamille code' .dev/logs/api.log | tail -n 1
```

- **Web changes** appear in the browser at once.
- **After changing Rust or SQL**, stop the script with Ctrl+C and start it again.
- **Your data stays** when you stop. `bash scripts/dev.sh --reset` starts with an
  empty database.
- **To look at the database**, run `(. .dev/psql.env && psql)`.

### Fill a local account with sample data

An empty account shows little. While `scripts/dev.sh` runs, create an account as
above. Then add four months of invented data to it from a second terminal:

```sh
(. .dev/cli.env && cargo run --locked --manifest-path api/Cargo.toml -p kamille-api --bin kamille -- \
  demo-seed alex@example.com)
```

Reload the page to see it. Add `--refresh` when the days have become old, or
`--remove` to take the data away. [Managing accounts](cli.md#fill-an-account-with-demo-data)
describes what it adds and what it refuses. The Music page stays hidden,
because the script sets up no Spotify. `.dev/cli.env` holds the settings of
the running database, and other commands of the account tool work the same way.

### What the script does

1. It installs the web dependencies and builds the API.
2. It creates a PostgreSQL cluster and a Redis folder in `.dev/`, with random
   passwords that stay there. Only you can read the folder, and Git ignores it.
3. It applies the migrations, the exercise catalogue and the grants with
   `kamille-migrate deploy`. This happens on every start.
4. It starts Redis, the API with its background jobs, and Vite. Everything
   listens on `127.0.0.1` only. PostgreSQL, Redis and the API get free ports.
5. When you stop it, it stops everything it started.

The script reads no `.env` file and passes no other settings from your shell
to what it starts. It refuses to run if `web/` contains an `.env` file that Vite would read.

Mail, push messages, picture uploads and provider connections are off. The
API's requests to other machines fail, except when you search for a place or
import a recipe from a link. Use `--online` to allow the rest, such as food searches.
Your browser still loads map tiles when you open a map.

### With Docker instead

The [quick start](../README.md#try-it-locally) builds and runs the whole
installation with `compose.yaml`, including file storage. You have to rebuild
the images after each change. `scripts/dev.sh` does not use or test this setup.

## Tests

Run these from the repository root. Each creates what it needs and removes it
afterwards. The times are from CI, without building the dependencies.

| Suite | Command | Time |
| --- | --- | --- |
| Rust format and lints | `cargo fmt --manifest-path api/Cargo.toml --all --check`<br>`cargo clippy --locked --manifest-path api/Cargo.toml --workspace --all-targets -- -D warnings`<br>`cargo clippy --locked --manifest-path api/Cargo.toml -p kamille-api --features queue-rehearsal --all-targets -- -D warnings` | 1 min |
| Crate layers | `python3 scripts/crate-layers.py` | 1 s |
| Rust tests without a database | `cargo test --locked --manifest-path api/Cargo.toml --workspace` | 1.5 min |
| Account tool | `cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --test cli -- --ignored` | 5 s |
| API with a database | `bash api/parity/ci.sh --local` | 3 min |
| Queues and background jobs | `bash scripts/queue-maintenance.sh` | 2.5 min |
| Repeated migrations | `bash scripts/migrate-deploy-test.sh` | 20 s |
| Web types | `(cd web && bun run --bun typecheck)` | 5 s |
| Web unit tests | `(cd web && bun run --bun test:ci)` | 2 min |
| Web build and browser check | `(cd web && bun run --bun build:spa && bun run --bun test:spa)` | 15 s |
| Whole app in a browser, macOS only | `(cd web && bun run smoke)` | [see its guide](smoke.md) |

- To run one web test, use `(cd web && bun run --bun test src/path/to/file.test.ts)`.
- To run some Rust tests, add part of their name to the `cargo test` command.
- The account tool test needs the PostgreSQL 16 programs on your `PATH`.
- The browser check needs Chromium once:
  `(cd web && bunx playwright-core install chromium)`.

## What CI runs

[CI](../.github/workflows/ci.yml) runs three jobs at the same time on every pull request.

| Job | What it covers | Time |
| --- | --- | --- |
| Web | Types, unit tests, the build and the browser check | 3.5 min |
| Rust, HTTP parity and queues | All Rust and database suites above, the dependency notices and `scripts/dev.sh --check` | 10 min |
| Compose rehearsal | Both images and a complete installation in Docker | 6 min |

The [release checks](releasing.md#check-a-change-locally) list every command.

## Adding a migration

1. Add `api/migrations/NNNN_what_it_does.sql` with the next number. Each file runs
   in one transaction, so leave out `BEGIN` and `COMMIT`. Never change a
   migration that is already on `main`.
2. Give the restricted database logins what the new code needs:

   | The API now | Change |
   | --- | --- |
   | reads a new table or column | [reader.json](../api/reader.json) |
   | calls a new function to write | [writer-grants.ts](../api/writer-grants.ts), its [test](../api/writer-grants.test.ts) and the startup check in [writer_db.rs](../api/server/src/writer_db.rs) |
   | uses it for sign-in or accounts | [auth.sql](../api/grants/auth.sql) |
   | calls it from a background job | [jobs.sql](../api/grants/jobs.sql) and the startup check in [jobs/mod.rs](../api/server/src/jobs/mod.rs) |

   The SQL for the reader and writer is generated from these files when it is
   needed. There is no generated file to commit.
3. Start `scripts/dev.sh` again to apply it to your data. If you change the file
   after that, its checksum no longer matches and you need `--reset`.
4. Run `bun test ./api/writer-grants.test.ts`, the Rust tests and the three
   database suites.

For an exercise in the catalogue, edit
[exercises.json](../web/src/lib/fitness/catalog/exercises.json) and start again.
It needs no migration.

## Common problems

- **Port 58081 is in use.** The API accepts sign-ins only from this address, so
  only one checkout can run `scripts/dev.sh` at a time. The browser suite uses the same
  port unless you add `--random-port`.
- **`api/parity/ci.sh` fails at the start.** It always uses ports 55432, 18080
  and 58085, so you cannot run it twice at the same time.
- **`No module named 'tomllib'`.** `scripts/crate-layers.py` and `scripts/rust-notices.py`
  need Python 3.11 or later. The `python3` that comes with macOS is older, so use
  for example `python3.13`.
- **PostgreSQL 16 was not found.** Other versions do not work, because the test
  suites and the installation use 16.
- **`cargo test` passes but a query is wrong.** The tests that need a database
  are ignored there. Run `api/parity/ci.sh --local` and the queue suite.
- **The dependency notices are out of date.** After changing `api/Cargo.lock`, run
  `cargo fetch --locked --manifest-path api/Cargo.toml`, then
  `python3 scripts/rust-notices.py`.

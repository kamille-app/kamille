# How Kamille is built

This guide is for people who want to change the code. It takes about fifteen
minutes and names the file to start reading in for each part. It has four parts.

1. [How it is today](#how-it-is-today)
2. [Where it is going](#where-it-is-going)
3. [Where a change goes](#where-a-change-goes)
4. [Which tests prove what](#which-tests-prove-what)

## How it is today

One Rust program does all the work on the server. It answers the web app, the
mobile app and AI assistants, and it runs the background jobs in the same process.

```text
 browser                     mobile app, assistants, webhooks
    |                                       |
    v                                       v
+--------------------------------------------------+
| web container: Caddy                             |
| serves the built web app, forwards the rest      |
+--------------------------------------------------+
                         |
                         v
+--------------------------------------------------+     +------------------+
| kamille-api                                      |---->| Strava, Todoist, |
| routes + sign-in + limits  |  scheduler + jobs   |     | TMDB, mail, ...  |
+--------------------------------------------------+     +------------------+
     |  five separate logins    |             |
     v                          v             v
 PostgreSQL                   Redis      S3 storage
 all data, features           job        photos and
 write through functions      queues     imported files
```

### Crates

Start with [api/Cargo.toml](../api/Cargo.toml). Each feature has a crate,
but not everything has moved into its own yet. Some features move in parts.

| Crate | What it holds |
| --- | --- |
| [api/server](../api/server) | The package `kamille-api`: the router, the worker and every feature that has not moved yet. It builds the API, the `kamille` account tool and `kamille-migrate`. |
| [api/crates](../api/crates) | One crate for each feature, such as [music](../api/crates/music/src/lib.rs): its routes, queries and jobs. The first lines of `lib.rs` say what it holds, and whether it is still empty. The server mounts the routes and runs the jobs. |
| [api/crates/shared](../api/crates/shared/src/lib.rs) | Pure helpers for text, dates, IDs and cursors. No web framework, database or HTTP client. |
| [api/crates/platform](../api/crates/platform/src/lib.rs) | Helpers that need a framework or the database, such as the reader check, request input, HTTP replies, mail, the encryption key and the public address, and what many features share: time zones, settings, connected services, files, and the catalogue of books, films and shows. |

Most features are still files in `api/server/src`.

- [public/](../api/server/src/public/mod.rs) holds the routes. A file such as
  `app_tasks.rs` serves the mobile app, `task_routes.rs` the web app.
- The files directly in `api/server/src` hold queries, calculations and some
  handlers that `public/` mounts. Those named `mobile_*` mostly serve the app.
- [lib.rs](../api/server/src/lib.rs) lists what the binaries, the tests and the
  examples share: accounts, jobs and a few provider helpers.
  [main.rs](../api/server/src/main.rs) declares the rest and starts everything.

[scripts/crate-layers.py](../scripts/crate-layers.py) runs in CI and enforces
which crate may use which.

- `shared` stays pure. `platform` may use only `shared`.
- A feature crate may use both, but no other feature.
- In a feature crate the [parts](#the-parts-of-a-feature-crate) of `src` know only what
  they may know. For example, `core` does not read the clock, `outbound` does not know
  HTTP, and `inbound` makes no query. Nothing else may be in `src` but `lib.rs`.
- Only the sign-in check may create `AppSession` or `SignIn`, the session of a request.
  A test uses `AppSession::for_tests()`.

- Only `api/server` knows the queue library. No crate names it.
- Each table, view and SQL function belongs to one feature, and only its crate names it. The
  settings of an account, `user_preferences`, belong to nobody, and no feature names them. See
  [data that two features read](#data-that-two-features-read).

An exception to the rules for feature crates goes in a `layers.toml` beside the `Cargo.toml`
of the crate, with a reason. The first lines of the script show the form. One that is no
longer needed fails the check. One for a file also says how often the file names the thing and
until when, and so does one for `user_preferences`. The check fails when it is named more often,
and when one crate waits for two different things. So a new query in a file that has an exception
usually shows, and the next part of a feature moves only after the last one is
[sorted](#how-to-move-a-feature). When all is well, the check prints how many exceptions are
left. The other rules have no exceptions. Music and health need none any more.

**What the check does not see**, so that whoever reviews a move reads it by hand:

- More queries after `use sqlx::query`, or more calls of a helper that was imported under another
  name. Only the import counts then.
- A query on a generic type in `core/`, such as `c.execute("…")`.
- A table whose name is put together from pieces, or comes from a type with `derive(Iden)`.
- SQL in a file named `database` or `rehearsal`, because the tests with a real database are
  there, in the folder `tests` of a crate, or outside the crate.

It can also see too much: for `user_preferences`, every string counts, also a message, a JSON key,
a file name or a comment inside SQL. If that is all it found, write it in other words, or take an
exception for the first step.

### How a request travels

Start with `router` and `boundary` in
[public/mod.rs](../api/server/src/public/mod.rs).

1. **Outer checks.** `boundary` sets a time limit of 45 seconds and writes one log line.
   Inside it, `dispatch` finds the client's address
   ([network.rs](../api/server/src/public/network.rs)), drops every header that is not on
   its list, and refuses a change to a web route if it comes from another site.
2. **Route.** There are four main groups: web routes under `/api`, app routes under
   `/api/v1`, `/api/auth` for sign-in, and routes that check their own
   credentials, such as webhooks, `/mcp` and OAuth. A few pages, such as public profiles
   and `/readyz`, work without a session.
3. **Sign-in.** `authenticated` asks [identity](../api/server/src/identity/mod.rs)
   for the session. The web uses only the cookie, the app only the bearer token.
4. **Limits.** [limits.rs](../api/crates/platform/src/limits.rs) counts reads and
   writes per account in memory, and signed-out requests per network. Some routes
   have a limit of their own.
5. **Input.** Many writes take `Input` ([input.rs](../api/crates/platform/src/input.rs))
   or `AppInput` ([app.rs](../api/crates/platform/src/input/app.rs)), which check the size
   and the JSON. Older handlers check the body themselves. Changes from the app carry an
   `Idempotency-Key`: the same request again gives the same result without doing the change
   again, and the same key with other content is refused.
6. **Turn.** One account changes its tasks one request at a time, except for comments and
   goals. With `Input` and `AppInput`, one `Idempotency-Key` also runs once at a time. The
   others wait up to five seconds in [lane.rs](../api/crates/platform/src/lane.rs), before they
   take a database connection that all accounts share. After that the answer is 503. A task
   change that waits too long in the database gets the same answer.
7. **Handler.** It reads through the reader login, or through a function if the reader may
   not see the data. It writes through a function.

The log line has the route's pattern, the method, the status and the time, and nothing
about the person.
Limits and sizes are in the [API notes](../api/README.md#request-boundaries).

### Database logins

Each part of the API has a login that can do only its own work. A mistake in a read
route then cannot change data or show a password hash.

| Login | What it may do | Start in |
| --- | --- | --- |
| Reader | Read the columns listed in [reader.json](../api/reader.json), in read-only transactions | [database.rs](../api/crates/platform/src/database.rs) |
| Writer | Call the `kamille_api_*` functions in [writer-grants.ts](../api/writer-grants.ts). It has no access to any table. | [writer_db.rs](../api/server/src/writer_db.rs) |
| Identity | Read and change accounts, sessions and passwords, directly in their tables | [auth.sql](../api/grants/auth.sql), [runtime.rs](../api/server/src/identity/runtime.rs) |
| Jobs | Call the `kamille_worker_*` functions | [jobs.sql](../api/grants/jobs.sql), [jobs/mod.rs](../api/server/src/jobs/mod.rs) |
| Push | Call the few functions that push messages need | the same two files |

The owner of the schema is a sixth login. It sets up and migrates the database, and the
`kamille` tool uses it. The API does not have it. Each API login has a small pool of its
own, so slow reads cannot use up the connections for sign-in. A server that
[saves nothing](configuration.md#a-server-that-saves-nothing) uses only Reader and Identity.

The reader sees most features' tables, such as tasks, workouts and food. It has no access
to `user`, `session`, `activity_comments`, the tables named `spotify_*` and some others
that `ready` in `database.rs` names. For those it gets views that leave out what it may not
see, such as `kamille_api_music_plays`. Some data, such as the feed, is read by the writer
login through a function.

### When the database is busy

A request can wait too long for a connection, for a lock or for a statement. Those three are
"busy", and `is_busy` in [database.rs](../api/crates/platform/src/database.rs) knows them.
Nothing is wrong then, and a second try usually works. Any other database error is a fault:
it is a 500 and is logged.

- **Code that uses the database returns the error.** It does not turn it into a status, a
  sentence or an empty result.
- **The route or the assistant tool answers it**, with `Contract::busy` for the web and the app
  and `Repeat::tool` for an assistant, all in
  [contract.rs](../api/crates/platform/src/contract.rs). Never with a bare 500, and never as if
  the input were wrong. One answer stays a 500 on purpose: a batch of Apple Health whose statement
  took too long, because the app then sends less.
- **The caller says whether a repeat is safe**, because only the caller knows what was saved
  before. `Repeat::Safe` is for when nothing was saved yet, or when the request has a key or an
  id that makes it happen once. The answer then has `Retry-After`. `Repeat::CheckFirst` is for
  the rest: it has no `Retry-After` and says that part may have been saved.
- **Reads share one layer**, `reads` in [mod.rs](../api/server/src/public/mod.rs), which says
  `Repeat::Safe` for every GET under it. Put a GET there only when a second one does no harm. One
  that saves something harmless, such as newer details of a film, is fine. The callback of a
  sign-in or a connection is not: its code works once. The layer replaces what the handler says
  itself, so a GET that needs `CheckFirst` must stay outside.

  **So give the layer only to a router in which every GET can be sent again.**
  All routes of connections, for example, include the callbacks. Under the layer, a client would be
  told to send a code again that is used up. A feature with both kinds keeps the reads in a router
  of their own:

  ```rust
  Router::new()
      .merge(reads_of_connections().route_layer(from_fn(reads::<false>)))
      .merge(connect_and_callback())
  ```

  In the end a crate needs no layer: it says so itself where it turns an error into an answer, as
  `failed` does in [music](../api/crates/music/src/inbound/web.rs). A
  [test](../api/server/src/public/busy_reads.rs) fails when a route of the website that ends in
  `connect`, `callback` or `setup` is under the layer. Look at any other one yourself.
  Changes may be under it, because they pass through untouched.
- **An assistant tool whose change is saved answers that it is saved**, also when it cannot read
  the result again: that part is left out. Assistants repeat a call that fails, often with a new
  `clientRequestId`, and would save it twice.

Tasks, food, recipes, workouts, music, books, films and shows with their imports, social pages,
notifications, the account, uploads, weather, Apple Health, and the dashboard's week with its goals
do this, and so do the session check and the access check of the assistants. Connections, the calendar, and the
pages that give an assistant access still answer 500 in most places. They follow, most of them when
they move to [their own crate](#where-it-is-going). [A
test](../api/server/src/public/busy_reads.rs) asks every GET behind the sign-in and lists the ones
that do not say it yet. A crate has one function for it in `inbound`, and a test that asks every
route without a database, as in [music](../api/crates/music/tests/busy.rs). Take the routes from
`routes.json`, so that a new one cannot be forgotten. While a part that has moved does not say it
yet, list its routes in that test one by one, by method and path, and expect their 500. Then a new
route beside them is not left out, and the list has to go when they say it.

### SQL in the repository

Start with [api/migrations](../api/migrations). `0001_initial.sql` holds the whole
first schema with its functions. Search it for `CREATE FUNCTION public.` and a name.

- A migration runs once, in order and in a transaction. Published files never change.
- The [grants](../api/grants) are applied again on every deploy. The SQL for the
  reader and the writer is generated from `reader.json` and `writer-grants.ts`.
- **The list of writer functions exists twice**, for the grants and in `writer_db.rs`. A
  [test](../api/writer-grants.test.ts) compares them.
  With the second the API checks at startup and in `/readyz` that the login can call
  every function it needs and has no rights on tables. If not, it does not start, or
  answers 503. Extra functions are fine if they are as well protected, so a deploy can
  add them while the previous version runs.

The API never migrates by itself. See
[migrations and database access](../api/README.md#migrations-and-database-access).

### Background jobs

Start with [registry.json](../api/server/src/jobs/registry.json), the list of all
jobs with their queues and schedules. [schedules.rs](../api/server/src/jobs/schedules.rs)
installs the schedules in Redis and [jobs/mod.rs](../api/server/src/jobs/mod.rs)
runs the jobs.

A request almost never puts a job into Redis. An SQL function stores the work to do, for
example in the table `kamille_api_effects`, usually in the same transaction as the
change itself. A loop in [jobs/effects.rs](../api/server/src/jobs/effects.rs), called a
pump, picks it up and either does the work or adds a job. A crash in between does not
lose it. **There is one exception.** If push messages are on, the pages of a library import
add their push message to Redis directly (`notify_devices` in `jobs/mod.rs`). That one is
lost if Redis does not answer.

A job that syncs a connected service works in short steps: take the work from the database,
call the service without an open transaction, store the result. Each step names its run or
its lease, so a job that lost its turn cannot save an old answer. Read
[the sync of music](../api/crates/music/src/inbound/jobs/run.rs) as an example.
[Background jobs](rust-jobs.md) describes every queue, job and flag.

### Outside services

Each client is next to the code that uses it. There is no common client yet.

| Services | Where |
| --- | --- |
| Weather and place search | [forecast.rs](../api/crates/health/src/outbound/forecast.rs), [places.rs](../api/crates/health/src/outbound/places.rs) in the `health` crate |
| Strava, Todoist, Hevy, WHOOP, Google Calendar, GitHub, Hardcover, TMDB | [jobs/](../api/server/src/jobs), one file or folder each. In the crate of its feature once that has moved. |
| Todoist, when a request needs its answer | [week/todoist/client.rs](../api/server/src/public/week/todoist/client.rs) |
| Spotify | [outbound/spotify.rs](../api/crates/music/src/outbound/spotify.rs) in the `music` crate. Its jobs are in [inbound/jobs/](../api/crates/music/src/inbound/jobs). |
| Recipes from any website. People enter the address, so [fetch.rs](../api/crates/platform/src/fetch.rs) refuses private networks. The covers of books come through it too. | the same file |
| Food data from USDA and Open Food Facts | [providers.rs](../api/server/src/public/nutrition_routes/providers.rs) |
| Apple push messages | [jobs/push.rs](../api/server/src/jobs/push.rs) |
| Ending an old Apple sign-in when an account is deleted | [legacy_apple.rs](../api/server/src/identity/legacy_apple.rs) |

[public/integrations.rs](../api/server/src/public/integrations.rs) starts and ends
connections for the web, and a job does the part that calls the service. Provider tokens are stored encrypted
([integration_key.rs](../api/crates/platform/src/integration_key.rs)).
[Optional integrations](integrations.md) explains what each service needs.

### Assistant connector

Start with [public/mcp.rs](../api/server/src/public/mcp.rs). `/mcp` speaks the Model
Context Protocol. [catalog.json](../api/server/src/public/mcp/catalog.json) is the
list of tools that assistants see, and [native.rs](../api/server/src/public/mcp/native.rs)
sends almost every call to a file in `mcp/native/`. Assistants sign in through
[public/oauth.rs](../api/server/src/public/oauth.rs) or with a token from the settings.
Some tables, functions and paths still use the connector's old name, Muse.
See [AI assistants](assistants.md).

### Mail

Start with [mail.rs](../api/server/src/identity/email/mail.rs), the only place that
sends mail. The API checks the mail settings at startup and logs whether mail is on.
A process that did not run this check cannot send. Settings are in
[email and privacy contacts](origins.md#email-and-privacy-contacts).

### Files and storage

Start with [files.rs](../api/crates/platform/src/files.rs) in `platform`. Photos and imports are
in S3 storage. The database knows who owns a file and who may see it. The API checks
that, then gives the browser a signed address that works for a limited time. Browsers
upload and download with such an address, not through the API. Shared pictures can have the
bucket's public address instead. The API reads an upload to check and resize it. The checks
are in [uploads.rs](../api/crates/platform/src/uploads.rs), resizing in
[pictures.rs](../api/crates/platform/src/pictures.rs) and deletion in
[jobs/storage.rs](../api/server/src/jobs/storage.rs). See
[storage origin](origins.md#storage-origin).

### How the web app talks to the API

The [web app](../web/src/routes) is static files. There is no JavaScript server. It
calls the same origin it came from: [Caddy](../web/Caddyfile) forwards `/api`, `/mcp`
and the OAuth paths to the API. In development [Vite](../web/vite.config.ts) does this.
[lib/http/api.ts](../web/src/lib/http/api.ts) adds the API's origin if it is a different
one. The session is a cookie that scripts cannot read.
See [building the web app](spa-build.md).

## Where it is going

**This part is a direction. Most of it does not exist yet.** The code today is as
described above.

`api/server` is too large to understand or compile in parts. The plan is one crate
per feature, in this order:

1. music
2. connections
3. books
4. watching
5. imports
6. social
7. health
8. fitness
9. nutrition
10. productivity
11. identity

### The parts of a feature crate

Each gets the same parts, for example in `api/crates/music/src/`.

| Part | What goes there | What it may not name |
| --- | --- | --- |
| `core/` | Types and rules. No I/O, so tests need no database. | Any framework, `kamille-platform`, the other parts, the clock |
| `outbound/` | What the feature calls: the database and outside services. It returns the types of `core` and the `Error` of `platform`. | HTTP types, `inbound`, `service` |
| `inbound/` | What calls the feature: HTTP routes and job handlers. It turns an `Error` into an answer. | A query, a client of an outside service, a module of `platform` that has one. Of SQLx only `PgPool`. |
| `service.rs` | What `api/server` calls as a library, such as for the dashboard or an assistant tool. | The same as `inbound`, and also HTTP types and `inbound` |

- **Typed data crosses from `outbound` to `core`.** `outbound` turns what SQL answers into
  a type. The type is in `core` if a rule or a job uses it, and in `outbound` if nobody
  else sees it. From there on JSON is only written, and nobody reads a value back out of it
  by the name of its key. `core` may write it: the form of an answer is a rule too, and a
  test without a database can compare it whole. A handler or `service.rs` puts the parts
  together.
- **The caller passes the time.** `core` takes `now` as an argument. Read the clock after
  the slow reads, right before the call.
- **Queries go through [database.rs](../api/crates/platform/src/database.rs)** in
  `platform`, which follows `DATABASE_PREPARED_STATEMENTS`. A query that forgets it fails
  for everyone whose database is behind a pooler, and no test here has one.

  | Helper | For |
  | --- | --- |
  | `rows(db, select)` | A query that SeaORM builds |
  | `scalar(sql)` | SQL with one column, such as an SQL function with one answer |
  | `record(sql)` | SQL with several columns, as a tuple or a struct with `FromRow`. A function that `RETURNS TABLE` needs `SELECT * FROM`. |
  | `command(sql)` | SQL whose answer does not matter, whatever its type. Run it with `execute`. |

  The type of an answer is checked only after the SQL has run. With a wrong one a change
  outside a transaction is saved and still reported as failed. Look the type up where the
  function is created. `scalar` does not compile with `()` for this reason.

  Each runs on a pool or, as `&mut *tx`, in a transaction from `pool.begin()`. For several
  reads that have to fit together, use
  `pool.begin_with("BEGIN ISOLATION LEVEL REPEATABLE READ, READ ONLY")`. If the number of
  conditions varies, build the text with `$1`, `$2` and so on, and bind in a loop. Never put
  a value into the text.
- **An entity names only columns that the reader may see.** A
  [test](../api/crates/platform/src/database/entities.rs) in `platform` compares every entity
  of every crate with [reader.json](../api/reader.json). It fails on a line it does not know.
- **The day of an account** comes from [zones.rs](../api/crates/platform/src/zones.rs). It
  returns data or an error. The functions of the same name in `input` are for handlers: they
  read the query and answer a wrong zone.

Code that combines several reads goes

1. into the handler, while only that handler needs it
2. into a function beside the handlers, in `inbound`, when several of them need it
3. into `service.rs`, when `api/server` calls it. It takes the pools and returns data or an
   `Error`, never a response, because only the caller knows what a failure means there. The
   dashboard, for example, shows its other shelves when `dashboard_music` fails.

What can be decided from data that is already read goes to `core` in every case.

### Data that two features read

**The feature that changes the data owns it.** Only its crate names the tables, views and
SQL functions. The others get the data in the first of these ways that fits:

1. **The server asks both.** The owner has a function in `service.rs` that returns the data,
   and the other one a function that takes it as an argument. The route stays in
   `api/server`, which calls the one and then the other, as the
   [dashboard](../api/server/src/public/week.rs) does with music.

   If the route belongs to the crate that asks, or if only what it has read shows whether it
   has to ask, **the server passes the function in** when it mounts the routes.
   [Connections](../api/crates/connections/src/service.rs) does it like this:
   - The crate has a struct `Asked` in `service.rs`, and `app_routes` takes it. The server
     fills it in one constant in [features.rs](../api/server/src/public/features.rs).
   - Code that is still in the server and calls a function of the crate which needs `Asked`
     passes the same constant. Two places do, because they answer with a connection as the
     list shows it: [the sync by hand](../api/server/src/public/app_connections/sync.rs), and
     [connecting Hevy in the app](../api/server/src/public/app_fitness/changes/connections.rs).
     That ends when they move.
   - In the crate, a layer gives `Asked` to the routes **above** it. A route that is added below
     `.layer(Extension(asked))` compiles and answers 500 at its first request. To forget `Asked`
     where the server mounts the routes does not compile.
   - It holds plain functions only, with no state and no pool. Each one gets the pool and the
     account when it is called, and its comment says which login it needs.
   - Each is named for what this crate asks, `erased_with_strava`, and not for the feature that
     answers. Its result is a plain one or has a type of this crate. The server turns what the
     other feature returns into that, so neither crate names the other.
   - Its error is the `Error` of `platform`, which goes up whole. So the handler answers the same
     as for a query of its own that fails, and a busy database stays one. Store that answer
     with only the other feature out of reach, before the move.
2. **One query reads both**, because it sorts, filters or counts pages across them. It belongs
   to the feature whose answer it is. That crate gets an exception for each name that it does
   not own, with the reason. Read a view of the owner rather than its tables.
3. **Nobody owns it**, such as the time zone of an account. Then one function in `platform`
   reads it, and the feature crates do not name it:
   - [zones.rs](../api/crates/platform/src/zones.rs): the zone and the day of an account
   - [preferences.rs](../api/crates/platform/src/preferences.rs): other choices in its settings,
     such as pounds or kilograms
   - [connections.rs](../api/crates/platform/src/connections.rs): the connected services, their
     switches, and the jobs that connect and disconnect them. A feature may change only its own
     services. `SERVICES` in the layer check lists them.
   - [files.rs](../api/crates/platform/src/files.rs) and
     [uploads.rs](../api/crates/platform/src/uploads.rs): the address of a file that an account
     may see, and what it sends. `avatars` has the profile pictures of people. What they do with a file by its key asks nobody who may see
     it. `BY_KEY` in the layer check lists which crate may name which of these functions: one
     whose SQL function checks the account and then gives it the key. Only the server erases
     and copies the files of every feature. A job or a handler that stores a picture from
     outside gets the storage from the server, as the trait `Covers` in
     [cover_store.rs](../api/crates/platform/src/cover_store.rs).
   - [posters.rs](../api/crates/platform/src/posters.rs): where TMDB has its posters
   - [catalogue.rs](../api/crates/platform/src/catalogue.rs): the pool that writes what
     Hardcover and TMDB say. What is asked there belongs to books and to watching. Like
     `cover_store.rs`, it has no query or request, so that `inbound` may name its types.
   - [media_jobs.rs](../api/crates/platform/src/media_jobs.rs): jobs about books and films that a
     request leaves for the worker
   - [effects.rs](../api/crates/platform/src/effects.rs): small work that a request leaves for the
     worker, such as the number on the app icon or a look at Todoist

   **No feature crate names `user_preferences`** once it is sorted. Each gets what it needs from a
   function in `preferences.rs`, or in `zones.rs` for the time zone and the day. If there is none
   yet, add it to `platform` in a pull request before the move. A small one that only your feature
   needs, such as `temperature_unit_of`, may come in the pull request that removes the exception,
   with a test of its rule. A query that reads the table together with other data, by a join or a
   subselect, may move as it is, with an exception in `layers.toml` that has `uses` and `until`.
   The second step splits the query and removes the exception. No such exception stays after that.
   Splitting means one more query, and that is fine. Say in the pull request what can
   disagree if something changes between the two reads, and why that does no harm. If the answer
   has to fit to other rows of the same moment, let the function take the transaction.

   | Feature | What it needs | Where it needs it |
   | --- | --- | --- |
   | Health | The unit for temperatures, for which `temperature_unit_of` is there. It follows the unit for distances if nobody chose one. | [outbound/weather.rs](../api/crates/health/src/outbound/weather.rs) |
   | Fitness | The rest timer and the units | [mobile.rs](../api/server/src/mobile.rs), [settings.rs](../api/server/src/settings.rs) |
   | Identity | The choice of notifications | [account.rs](../api/server/src/public/account.rs), [preferences.rs](../api/server/src/public/preferences.rs) |
   | Productivity | Nothing. The weekly goals stay in `api/server`, which reads them and the zone and passes both in. | [week/todoist.rs](../api/server/src/public/week/todoist.rs) |

   The SQL functions that save or read a choice are not meant. Each belongs to the feature that
   calls it.

Three files combine so many features that they **stay in `api/server`** for good:

| File | What it answers | Fitness supplies | Productivity supplies | Others supply |
| --- | --- | --- | --- | --- |
| [training_week.rs](../api/server/src/training_week.rs) | The week on the dashboard and in the app | The workouts of each day | The tasks done and due on each day | Nutrition: food, water and goals. Health: the WHOOP days. |
| [weekly_goals.rs](../api/server/src/weekly_goals.rs) | The weekly goals and the list of workouts below them | The days with a workout, and that list | The tasks done, here and in Todoist | Nutrition: the days with food. Health: the WHOOP day of a workout. |
| [mobile_settings.rs](../api/server/src/mobile_settings.rs) | The profile and the settings in the app | The rest timer, and if workouts go to Hevy | Nothing | Connections: the state of each service, and if GitHub totals are shared. Identity, social, watching, nutrition, health and music: their own settings. |

For the moves of fitness and productivity this means:

- **They take** the handlers, queries and jobs of workouts, exercises, routines and measurements,
  and those of tasks, GitHub and Todoist. That includes the client for Todoist in
  [week/todoist](../api/server/src/public/week/todoist/client.rs).
- **They leave** the three files and the routes `/api/training-week` (only its GET, as `health` has
  the POST), `/api/v1/training-week`, `/api/weekly-goals` and `/api/fitness/summary`. The app's
  route is in the router of
  [app_fitness.rs](../api/server/src/public/app_fitness.rs) and has to get out of it first.
- **Until a feature is sorted**, the three files read its tables themselves. The layer check
  allows that, because it does not ask the server. When its queries go to `outbound/`, each
  part becomes a function in its `service.rs`, and the file here puts the parts together.
- **A crate cannot call the server.** What a feature needs from there moves to `platform` or
  `shared` before the feature does.

A change works the same way. If one change touches the data of two features, one SQL function
makes it, and the feature of the route owns that function.

`crate-layers.py` fails if two crates name the same table, view or function and not exactly
one of them does so without an exception. Expect such exceptions: 29 names are used by
two or more features, most of them by the feed and the statistics. An exception that is not
needed yet fails too, so the second of two moves can only add it after the first is on `main`.
The check reads the text of the SQL in `src`
and in the `.sql` files of the crate, not what an SQL function does inside. It leaves out the
folder `tests` and every file named `database` or `rehearsal`.

### What belongs where

These were open, because the code is used by two features or lies beside that of another one.
They are decided:

| What | Where it belongs |
| --- | --- |
| The sync by hand, in [sync.rs](../api/server/src/public/app_connections/sync.rs) | Connections. It also mounts those addresses, for books and fitness too. |
| The workouts from Strava in [stored_reads.rs](../api/server/src/stored_reads.rs) | Fitness |
| Connecting Hardcover and Todoist, in [library_connection.rs](../api/server/src/jobs/library_connection.rs) | Connections takes the next ticket. Books asks Hardcover, in [hardcover/connection.rs](../api/server/src/jobs/hardcover/connection.rs), and productivity asks Todoist, in [todoist/connection.rs](../api/server/src/jobs/todoist/connection.rs). The server joins them in [effects.rs](../api/server/src/jobs/effects.rs). |
| What disconnecting Strava erases, `erased_with_strava` in [stored_reads.rs](../api/server/src/stored_reads.rs) | Fitness. The server passes it to connections, as it passes when Spotify can sync again from music. |
| The views `kamille_api_calendar_enabled`, for who may connect Google Calendar, and `kamille_api_github_sharing`, for whether a person shares the totals of GitHub | Connections. Social gets the second answer from the server when it moves. |
| The AI apps and connector tokens of an account: the lists, `ai_apps` and `connector_tokens` in [about.rs](../api/server/src/about.rs), and ending their access, in [app_connectors.rs](../api/server/src/public/app_connectors.rs) and [removal_mutations.rs](../api/server/src/removal_mutations.rs) | Identity, with the SQL functions `kamille_api_muse_capacity` and `kamille_api_web_removal`. The server mounts these addresses itself until identity moves. |
| Who may see a public profile, in [profiles.rs](../api/server/src/public/social/profiles.rs) | The server checks the session and passes the viewer to social. |
| The jobs that import a library, in [imports/](../api/server/src/jobs/imports) and [tmdb/letterboxd.rs](../api/server/src/jobs/tmdb/letterboxd.rs) | Imports. Books and watching keep the clients for Hardcover and TMDB. What an import asks Hardcover is in [for_imports.rs](../api/server/src/jobs/hardcover/for_imports.rs), and the server gives it to the job, in [imports.rs](../api/server/src/jobs/imports.rs). |
| Notifications: the list in [notice_reads.rs](../api/server/src/notice_reads.rs), marking as read in [notifications.rs](../api/server/src/public/notifications.rs), the number of unread ones, and the choice of what to be told in [notice_settings.rs](../api/server/src/notice_settings.rs) | Identity, as the last part of its move. The app's home page still reads the number of unread ones together with the rest. |
| `GET /api/v1/settings` and `PATCH /api/v1/settings/privacy`, in [mobile_settings.rs](../api/server/src/mobile_settings.rs) | The server, because they show what many features supply. Identity supplies its own part, and one function that checks and saves the change. |
| Push messages, in [jobs/push.rs](../api/server/src/jobs/push.rs) | The server, with the keys for Apple and the queue. A job of a crate calls `platform::jobs::alert`, and the server passes in the function that adds to the queue. A page that has to know if push is on, such as the list of devices, gets a yes or no from the server. |

Books, watching and imports have files of their own in
[public/media/](../api/server/src/public/media.rs). What all three need is in `platform`:
[media_changes.rs](../api/crates/platform/src/media_changes.rs) reads the fields of a change
and words the refusals.

### Which features can move at the same time

Those of one wave, in any order. Connections and books meet at the sync by hand and its
history: `/api/v1/books/sync` and `/api/v1/books/syncs` belong to connections, which mounts them
itself. Until the sync has moved, its address stays in
[app_books.rs](../api/server/src/public/app_books.rs). A feature waits for those of
the wave before that it asks for data, and not for the others. Fitness asks only connections
and health, so it can move while the rest of wave 1 does.

| Wave | Features | Names in SQL that two of them have |
| --- | --- | --- |
| 1 | Connections, books, health, productivity, nutrition | `integration_providers`: connections and books. |
| 2 | Watching, fitness, identity | `storage_files`: fitness and identity |
| 3 | Imports, social | `screen_titles` |

**For nutrition:** [check_ins.rs](../api/server/src/jobs/check_ins.rs) queues its push messages
itself, each with an id of its own such as `weekly-…`, so that a second try sends none twice. Do
not replace that with `platform::jobs::alert`, which has no place for an id. The server passes
in a function that adds the message with its id.

**Most of the work comes before the move.** A feature needs stored answers and a test for its
jobs, [both](#how-to-move-a-feature) before any of its code moves. Many have them by now. The
answers are in [tests/direct](../api/server/tests/direct), so look there what yours still lacks.
These tests only add files, so they can be written for all features at once.

#### What is left to move

[features.py](../scripts/features.py) prints this table. Replace it after a move. CI runs it
with `--check`, which fails if a shared name is wrong here, or the lines of code by more than a
tenth and 100. It does not compare the lines of tests.
`python3 scripts/features.py books` lists the files of one feature, what they take from other
files of the server and who takes something from them.

| Feature | Lines | Lines of tests | Names in SQL that another feature has too |
| --- | --- | --- | --- |
| Connections | 1,127 | 976 | none |
| Books | 3,966 | 3,518 | 5: watching, imports, social |
| Watching | 4,318 | 2,910 | 8: books, imports, social |
| Imports | 3,509 | 3,174 | 4: books, watching, social |
| Social | 4,029 | 540 | 10: books, watching, imports, fitness, productivity, identity |
| Health | 1,776 | 2,408 | none |
| Fitness | 11,217 | 5,092 | 5: social, nutrition, identity |
| Nutrition | 14,856 | 5,270 | 3: fitness, identity |
| Productivity | 13,671 | 5,241 | 1: social |
| Identity | 6,703 | 2,833 | 2: social, fitness, nutrition |

It counts only `api/server`, so the lines go down with every move. For comparison, music had
about 5,300. A module counts for the feature in the comment above its `mod` line, such as
`// books`. If one file holds modules of two features, write such comments there too. The script
fails on a comment that names no feature and on a module that belongs to nobody. It does not
see what an SQL function does inside, and not how much of a crate is still unsorted: that is
what `crate-layers.py` prints. When a feature has moved, the names that it shared with
the others are missing here, so look at [the waves](#which-features-can-move-at-the-same-time)
too.

### How the move goes

- **It stays one program to deploy.** `api/server` puts the features together.
- **Traits only in front of outside services**, so that a test can replace them. Code that uses the
  database calls it directly. A service that is asked one thing without a sign-in, such as the
  weather, needs no trait: a stand-in on this machine answers for it.
- **SQL functions stay, called with SQLx.**
- **A move does not need SeaORM.** SQL written by hand can move as it is. Only the call
  changes, to `record`, `scalar` or `command`. Move a read to SeaORM when it gets simpler, as
  [music](../api/crates/music/src/outbound/reads.rs) did: SeaORM builds the query, so the
  compiler checks its columns, and SQLx runs it.
- **Shared code moves first**, to `platform` or `shared`. Otherwise the first feature
  crates would depend on each other.
- **A move changes no behavior.** Routes, answers and settings stay the same. There are two
  exceptions, and the pull request lists each case of them. A query of a job that ignored
  `DATABASE_PREPARED_STATEMENTS` follows it after the move. Input that was checked inside a
  transaction is checked before it, so a wrong request is refused as wrong also while the
  database is busy.

These pull requests are the first steps:

- [#39](https://github.com/kamille-app/kamille/pull/39) moved the encryption key and the origin helpers to `platform`.
- [#41](https://github.com/kamille-app/kamille/pull/41) made mail depend on a check at startup.
- [#42](https://github.com/kamille-app/kamille/pull/42) moved small JSON and paging helpers from music to `shared`.
- [#45](https://github.com/kamille-app/kamille/pull/45) removed calls to a worker that no longer exists.
- [#88](https://github.com/kamille-app/kamille/pull/88), [#95](https://github.com/kamille-app/kamille/pull/95)
  and [#98](https://github.com/kamille-app/kamille/pull/98) moved music and sorted it.
  [How to move a feature](#how-to-move-a-feature) has the steps.

Until a feature has its crate, put new code next to the existing code. Do keep
calculations in functions of their own, without a request or a query in them. They can
then move to `core/` as they are.

## Where a change goes

Some lists have to change together. A check finds most mistakes, but not all. Where
nothing checks it, this guide says so.

**Lists that every feature shares are grouped by feature**, with the name of the feature or an
empty line between two groups. Add and remove only inside your group and keep the names, even
over an empty group. Git then merges two features that change the same list. Where a name
comes back later in a list, it keeps its neighbors apart. Never add at the very end of a JSON
list, because the last line has no comma. `registry.json` can have no names: add after the
first job of your feature. A feature without a job starts a group above that of
the next one, or above productivity for identity, with an empty line on both sides.

### A route

1. Write the handler in the file of its area in `api/server/src/public/`, or in `inbound/`
   if the feature has a crate, and add it to the router in that file. App routes start with
   `/api/v1`.
2. Add it to [routes.json](../api/routes.json), to the routes that start the same way.
3. If it reads a new column, add that to [reader.json](../api/reader.json).
4. For an app route, describe it in [docs/api-v1](api-v1.md). Give each JSON example a name.
5. Test it over HTTP in [tests/direct](../api/server/tests/direct).

The web container answers 404 for `/api/admin`, `/api/private` and `/api/internal`,
so do not use those names.

| If you forget | What happens |
| --- | --- |
| To mount a route that is in `routes.json` | `cargo test` fails |
| To list a route that is mounted | `cargo test` fails |
| A column in `reader.json` | The query fails. `cargo test` shows it for an entity of a feature crate, and only a test with a database for other SQL. |
| The documentation | **Nothing notices.** The web tests check only that examples are named and valid JSON. |

### A migration

Add `api/migrations/NNNN_what_it_does.sql` with the next number, without `BEGIN` and
`COMMIT`. The migrator refuses a gap or a changed file.

The previous version of the API may still be running while a deploy migrates. Do not
remove or rename a table or column that it uses, **or only requires at start**: every column
in [reader.json](../api/reader.json) and every function in
[writer_db.rs](../api/server/src/writer_db.rs). See
[update the database before a deploy](self-hosting.md#update-the-database-before-a-deploy).

A `kamille_api_*` function, or a column, view or table that the reader may see, goes in two
releases once nothing uses it:

1. **Stop requiring it.** Name it in [retired.json](../api/retired.json): a function, or the
   columns of a table or view. Take a function out of `writer_db.rs` too. Everything else
   stays, also its rights, so the database does not change.
2. **Drop it in a migration**, once every installation that matters runs the first release.
   In the same change, take it out of `retired.json`, `reader.json`,
   [writer-grants.ts](../api/writer-grants.ts) and its test.

`bun test ./api/writer-grants.test.ts` fails if the code still names something retired, and
`api/parity/ci.sh` if a function, view or default in the database still uses it.

[sql-callers.py](../scripts/sql-callers.py) finds the functions. In CI it fails when you take
away the last call of one and do not do step 1. It does not look at columns, views or tables.

### An SQL function

Create it in a migration. Copy the header of a similar one: `SECURITY DEFINER`, a
fixed `search_path`, and `REVOKE ALL ... FROM PUBLIC`. Then give it to a login.

**A `kamille_api_*` function** needs

- its signature in [writer-grants.ts](../api/writer-grants.ts) and in `expected` in
  [writer_db.rs](../api/server/src/writer_db.rs), both with the type of the result
- its grant in [writer-grants.test.ts](../api/writer-grants.test.ts), and there also the
  number of functions, and the name if the result is not `jsonb`

If you forget one, `bun test ./api/writer-grants.test.ts` fails. If you forget the `REVOKE`,
applying the writer's grants fails, and with it `api/parity/ci.sh`.

**A `kamille_worker_*` function** needs

- its grant in [jobs.sql](../api/grants/jobs.sql)
- a line in `connect_database` in [jobs/mod.rs](../api/server/src/jobs/mod.rs)
- for the push login only, also the number of functions in the test named below

If the second is missing, `cargo test` fails in `exclusive_functions_match_the_startup_check`
([kamille-migrate.rs](../api/server/src/bin/kamille-migrate.rs)). That test also lists six older
functions that the startup check leaves out. If both are missing, the job fails when it calls
the function.

**Do not remove a function of either kind, or change its arguments or its result.** During a
deploy the previous version still calls it, and checks at startup that it exists. Add one with
a new name.

To remove one that nothing calls takes two releases, and `python3 scripts/sql-callers.py`
says which these are. For a `kamille_api_*` function, see
[a migration](#a-migration). A `kamille_worker_*` function does not go into `retired.json`:

1. Take its line out of `connect_database`. Keep its grant in `jobs.sql`, and name it in the
   list `unchecked` of `exclusive_functions_match_the_startup_check`.
2. In a later release, drop it in a migration. In the same change, take it out of `jobs.sql`
   and out of `unchecked`.

**Nothing notices if something still calls a worker function that is on that list.** Run the
script before you add the name. It must say that nothing calls it.

### A background job

1. Add it to [registry.json](../api/server/src/jobs/registry.json), to the jobs of its feature.
2. Add its handler where [jobs/mod.rs](../api/server/src/jobs/mod.rs) compares job names: a
   scheduled job to the second `match` in `launch`, any other to the first.
3. To start it from a request, store the work to do through an SQL function and pick it up in a pump.
4. Add it to the list of jobs at the end of
   [schedules.rs](../api/server/src/jobs/schedules.rs), at the same place as in the registry.
   `cargo test` fails without it.
5. Describe it in [background jobs](rust-jobs.md), in the entry of its feature, and give it a
   turn in [consumers.rs](../api/server/src/jobs/consumers.rs), below the name of the feature
   in `others` or in a function of its own. That part of the
   [queue rehearsal](../scripts/queue-maintenance.sh) runs every job on the list and
   fails when one has no handler or did not run. An outside service has a local stand-in
   there: write its address as
   `kamille_platform::outside::service("https://…")`. In a normal build that is the
   address itself. `python3 scripts/outside.py` fails when an address is written
   without it and is not on its list of exceptions.

   To start the real program against a stand-in, build it with `queue-rehearsal` and set
   `KAMILLE_REHEARSAL_STAND_IN` to the stand-in's address, such as `127.0.0.1:4000`. Only
   an address of the same machine is accepted, and if a proxy is set too, `NO_PROXY` has
   to list that address. Without the setting nothing answers. A build without the feature
   does not know the setting, and a release build with the feature does not compile.

In a feature crate the handler is a plain function that takes the pool and the data of the job.
It does not know the queue. If it has to add another job or send a push message, it returns what
to add, or the server passes it an async function that does it. If a failure must not be tried
again, its error says so, and the server turns that into the error of the queue library.

The rehearsal compares the installed schedules with the registry. **Do not simply edit
an existing schedule.** The API refuses to start if Redis has another definition under the
same ID.

### A setting

Read it with `env::var` where it is used. If a wrong value is dangerous, check it at
startup. Say what happens without it.

A setting that every installation needs goes in [compose.yaml](../compose.yaml). The API
container reads optional ones from `.env.integrations`. Describe it in the guide for its
topic, such as [hosting](self-hosting.md), [integrations](integrations.md) or
[origins](origins.md), and add it to the [reference](configuration.md).
[settings.py](../scripts/settings.py) compares the reference with the code in CI.

### An assistant tool

1. Add it to [catalog.json](../api/server/src/public/mcp/catalog.json) and handle its name
   in a file in `mcp/native/`. If the feature has a crate, call its `service.rs` from there.
   The tools stay in `api/server`, because they share one list, one dispatch and one form of
   answer.
2. Update the digest in [connector-schema.ts](../api/parity/connector-schema.ts). It is
   there so that nobody changes the list by accident. Both rehearsals fail without it.
3. Replace the table in [AI assistants](assistants.md#tools). **Nothing checks this.**

Mark a tool that only reads with `readOnlyHint`. An assistant without write access
sees only those.

### Something else

| Change | Also do |
| --- | --- |
| A Rust dependency | Run [rust-notices.py](../scripts/rust-notices.py). CI compares the notices. |
| A file that signs uploads | Update the [web test](../web/src/lib/files/staged-upload.guard.test.ts) that lists those files. |
| A crate that works on files by their key | Add it to `BY_KEY` in [crate-layers.py](../scripts/crate-layers.py). |
| A renamed Rust or SQL file | Run the web tests too. Some of them read files in `api/`. |
| A document or a file that one links to | Run `python3 scripts/doc-links.py`. |

## Which tests prove what

Run everything from the repository root. The times are from CI and include compiling
the tests. See also the [prerequisites](../api/README.md#local-verification) and the
[full list of commands](releasing.md#check-a-change-locally).

| Suite | What it proves | Time |
| --- | --- | --- |
| Rust unit tests<br>`cargo test --locked --manifest-path api/Cargo.toml --workspace` | Calculations, parsing, limits, turns, that listed routes exist, and that app routes need a token. No database. | 2 min |
| HTTP tests<br>`bash api/parity/ci.sh --local` | The real program with PostgreSQL, Redis and made-up accounts: every area over HTTP, sign-in, repeated writes, and what each login may do | 7 min |
| Queue rehearsal<br>`bash scripts/queue-maintenance.sh` | Migrations that fail or run twice, the SQL of the jobs, the sync of connected services against local stand-ins, and the queues | 7 min for each half |
| Account tool<br>`cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --test cli -- --ignored` | The `kamille` command with a real database | 5 s after the unit tests |
| Repeated deploys<br>`bash scripts/migrate-deploy-test.sh` | That `kamille-migrate deploy` can run again on an existing database | 30 s |
| Web unit tests<br>`(cd web && bun run --bun test:ci)` | Components, dates, forms, and rules about the source | 2 to 3 min |
| Browser check<br>`(cd web && bun run --bun build:spa && bun run --bun test:spa)` | The built web app starts in Chromium with made-up answers and a strict security policy | 15 s |
| [Browser suite](smoke.md) | People's real paths through the web app, API and database. macOS only, not in CI. | several minutes |
| Compose rehearsal<br>`bash scripts/compose-test.sh` | A new installation, with both images built from the source: start, sign-in, upload, backup and restore. Needs Docker. | 7 min |

`api/parity/ci.sh` has two halves. The first runs the HTTP tests in
[tests/public_api.rs](../api/server/tests/public_api.rs), the sign-in tests and the database
tests of every feature crate. In [tests/connections/](../api/server/tests/connections/main.rs)
it starts the program with its workers on a database of its own and lets a local stand-in
answer for the connected services. It connects each of them the way a browser does, and
compares the whole database before and after a disconnect with what the privacy page
promises. It also sends a profile picture and a progress photo the way the phone app does, to
a stand-in for the storage, and opens what the app then shows. And it searches for a film on the
website, with a stand-in for TMDB. It also compares parsers in Rust with those in the web app,
in the tests named `matches_spa`. The second takes away one right, index or trigger at a time and expects
`/readyz` to answer 503.

Most of these tests wait: for a limit of five seconds in the database, or for a service that
does not answer. So both scripts run some beside each other. Every ignored test in
`tests/public_api.rs` gets a program, a copy of the databases and a number of Redis to itself,
also a new one. Only the two that the checks of the script look at afterwards stay in the first
database. A test can't rely on the rows of another one. `TESTS_AT_ONCE` says how many run at the
same time. It is 4 unless you set it, and 1 is one after the other. A test that takes longer
than ten minutes (`TEST_SECONDS`) ends the script, which then shows what each one wrote.

### Run one alone

- **A Rust unit test:** add a part of its name.
  `cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --bin kamille-api lane::`
- **A web test:** name the file.
  `(cd web && bun run --bun test src/lib/http/api.test.ts)`
- **A flow of the browser suite:** use `-t`, see its [options](smoke.md#options).
- **The HTTP tests without the second half:** `bash api/parity/ci.sh --direct-only`.
- **The stored answers of one area, the tests with stand-ins for outside services, or one job
  of the queue rehearsal:** `bash api/parity/ci.sh --answers NAME` for `NAME_answers.rs`,
  `bash api/parity/ci.sh --connections NAME` for `tests/connections/NAME.rs`, and
  `bash scripts/queue-maintenance.sh NAME` for the line `jobs_of NAME`. The other HTTP tests
  can't run alone yet.

A web test must not compare its own time with the clock: a busy machine is many times slower.
To keep code from getting slow on long input, compare two sizes with
[growth.ts](../web/src/test/growth.ts). To wait for the page, use `findBy…` or `waitFor`.

`cargo test` skips the tests marked `#[ignore]`, because they need a database that one of
the scripts prepares. A passing `cargo test` therefore says nothing about a query.

## How to move a feature

What moving music taught. Each step is a pull request of its own, from `main`.

**1. Keep today's answers.** Before any code moves, write a test that stores every answer of
the feature whole: status, headers and body. [answers.rs](../api/server/tests/direct/answers.rs)
asks and compares. You give it accounts, a list of reads and a list of changes, as in
[music_answers.rs](../api/server/tests/direct/music_answers.rs). Add your file to the list at
its top. `api/parity/ci.sh` loads `NAME_answers.sql` by itself and fails if one of the three
files has no test. Run it on the old code twice, then with the clock moved
(`scripts/at-time.sh answers NAME`), and commit the result.

- Use accounts of its own: one with everything, one whose connection ended, one with nothing,
  and a request without a sign-in. Include wrong input, every page of a list, and each
  change sent twice.
- Give every row its own time, so that an answer shows which row it came from. Add ties,
  empty values and rows that have expired.
- Give the rows fixed ids, and times with a fixed distance to one newest row. The test reads
  the time of that row first and stores each time as its distance, such as
  `<newest -60 min>`.
- Ids that a change makes up differ in every run. The test replaces each id that is not in the
  fixture with a name by the order in which it first appears, such as `<id 1>`. So the same id
  stays recognizable in later answers.
- If two runs still differ after that, the code promises no order there. Sort that list in
  the test.
- Jobs need a test of their own, see [Jobs that call a service](#jobs-that-call-a-service).
- Look for what the server asks of your feature outside its routes and jobs, such as the forecast
  in the daily email. Neither the stored answers nor the test of your jobs reach that, so give it a
  situation of its own before you move it.

**2. Move the files**, and change nothing else in them than what the move needs. In this order:

1. List who uses the feature: routes, jobs, other features. `scripts/features.py NAME`
   [starts that list](#what-is-left-to-move). It counts each file for one feature, so also
   search the server for the name of yours: part of the weather was in `settings.rs`, in
   `jobs/mod.rs` and beside the devices of an account. What another feature needs too
   goes to `platform` or `shared` first, in a pull request of its own.
2. Split the files that hold two features, still inside `api/server`. If they share a helper
   that words the refusals of both, take only what your SQL functions can raise or answer. Read the
   functions to see which that are: errors with a code, and answers such as
   `{"code":"signed_out"}`. If one handler serves several features by the path, read all of it
   before you take your case out: what it does before and after the `match`, and which layers its
   router has. Say in the pull request what your case used of that. A few handlers that share no
   helper can go straight to the crate. The pull request then has a table of where each came from.
3. Move the files with `git mv`. A file that already fits one layer goes straight there: a client
   of an outside service to `outbound/`, rules to `core/`. Only a file that mixes layers goes to
   `inbound/` for now. That is there already, empty, and
   the server mounts its `web_routes` and `app_routes`. Then change what the files
   import: names from the crate root of the server, such as `crate::ApiError`, come from
   `kamille_platform` or `kamille_shared` now. Make `pub` only what the server calls. A handler
   that counts requests keeps taking `Extension<Arc<Limits>>` from the server. Never make
   `Limits` in the crate: everybody would get a second allowance there. Some paths are
   counted in the sign-in check in [public/mod.rs](../api/server/src/public/mod.rs), before the
   general limit. They stay there until identity moves, because in a handler they would
   count after it. Add an
   exception in the `layers.toml` of the crate for each rule that a file breaks. Several for one
   file are normal. All have the same `until`, such as "the weather is sorted".

   If this part then has to wait for another pull request before it can be sorted, files that need
   no exception can still move. If the next part cannot wait either, give all exceptions of the
   crate one `until` that names both, such as "the weather and the calendar are sorted", and say
   why in the pull request. Whoever reviews that move decides if it is worth it.
4. Change the places in this table, and search the repository for the old paths.

| Place | What | If you forget |
| --- | --- | --- |
| `Cargo.toml` of the crate | What the files use, and `test-sessions` of `platform` for tests | It does not compile |
| `queue-rehearsal` of the crate | Nothing. Every crate has the feature, and the rehearsals turn it on through the one of `api/server`. A job gives the address of an outside service to `kamille_platform::outside::service`. | |
| [outside.py](../scripts/outside.py) | The path of a moved file that is on its list | `outside.py` fails |
| [public/mod.rs](../api/server/src/public/mod.rs), [main.rs](../api/server/src/main.rs) | Remove the old routes and modules | `cargo test` fails |
| [public/features.rs](../api/server/src/public/features.rs) | A layer that the old routes had for themselves, such as the one with the limits, and the [functions that the crate asks for](#data-that-two-features-read). Nothing else. The layer `reads` says that a read can be sent again. Give it only to a router in which [every GET](#when-the-database-is-busy) had it. If the crate also begins or completes connections, let it offer those reads as a router of their own, such as `web_reads`, and put the layer on that one: the code of a callback works once. It goes as soon as the routes say that themselves. Routes that work without a sign-in, such as webhooks, get a router of their own, merged where they were. | The route answers 500 or 401, or `cargo test` fails |
| [jobs/mod.rs](../api/server/src/jobs/mod.rs), [effects.rs](../api/server/src/jobs/effects.rs) | The calls of its jobs. Their names in `registry.json` stay. Clippy refuses `Result<_, ()>` for a public function. Return the `Error` of `platform`, and let the server make its plain failure of it. | It does not compile, or the queue rehearsal fails |
| A job test that stays in `api/server`, because its setup is shared | The path of the job in it | Only a build with `--features queue-rehearsal` fails |
| [statements.rs](../api/server/src/jobs/statements.rs) | Take a file off its list when its last query follows the setting. The test reads every crate, so each query of a job is converted to the [helpers](#the-parts-of-a-feature-crate) as it moves. | `cargo test` fails |
| Tests of `api/server` that list the routes of several features | Move the lines of your routes to a test in the crate | They answer 404 there |
| [queue-maintenance.sh](../scripts/queue-maintenance.sh) | The package name of each job test that moved | The rehearsal says that the test is missing |
| `lib.rs` of the crate, and every guide that links to a moved file | That it is no longer empty, and the new paths. Remove its rows in [What belongs where](#what-belongs-where) once they are sorted. | `doc-links.py` finds dead links only |
| Web tests | The paths of the Rust files that they read | The web tests fail, or a search for files finds none |

The crates are already in `api/Cargo.toml`, `api/server/Cargo.toml` and the
[Dockerfile](../api/Dockerfile). A feature that is not in the list above needs a line in each, in
`features.rs`, and its name in every shared list.

**3. Sort one area at a time**, until no exception is left, and before the next part of the
feature moves in: first rules into `core/`, then
queries into `outbound/`, then what the server calls into `service.rs`. Start each with the
types. For a query that moves to SeaORM, first write a test with a real database, in a module
named `database` below `outbound`. Follow
[reads/database.rs](../api/crates/music/src/outbound/reads/database.rs). `api/parity/ci.sh`
finds it, and fails if a crate has an ignored test that no script runs.

**4. Change behavior last, if at all.** The stored answers have to stay the same in steps 2 and
3. An answer for a [busy database](#when-the-database-is-busy), for example, comes after them.

**A feature that changes data** keeps its SQL functions. `scalar` or `record` calls them, and
`command` if the answer does not matter. Keep the
steps that belong together in one function of `outbound` that begins and commits the
transaction. It returns an `enum` of what can happen, such as `Saved`, `Replayed` or
`KeyReused` in [feed.rs](../api/crates/music/src/outbound/feed.rs), and turns the SQLSTATEs
that the function raises into it. Only the handler knows the status and the sentence. An
error that is not in the `enum` goes up whole, so that a busy database stays one.

**Traps**

- **Order.** SQL with `ORDER BY` on one column has no order for ties. Name a last column that
  is unique, and say where empty values go.
- **Types.** An `int4` is an `i32`, and a wrong type fails only when the query runs. Select
  only the columns you need: some columns of a view count rows.
- **Time.** Read the clock after the slow reads. A time from before them shows rows that have
  expired since.
- **Lost errors.** `unwrap_or` on a result hides a failure from the log too. Convert it to an
  `ApiError` first, which logs it.
- **Two moves at once.** Git merges them without a conflict, and the result can still fail: both
  name one table, or each removed one of the last two uses of an import. **Before you merge a
  move, merge `main` into it and run all checks again**, also if GitHub shows no conflict. Pull
  requests that move code or add stored answers therefore merge one at a time: their tests share
  one database and several files.
- **Tests that go with the old code.** Before you delete or move a test, list what it tests. What
  is still in use needs another test first.
- **Functions in SQL that look unused.** When the last call in Rust goes, other SQL functions can
  still call the function. PostgreSQL does not notice: it lets you drop it, and the callers fail
  later. Search the migrations too, and name both kinds of callers in the pull request.
- **A comparison that was refused.** If you send the same steps to the old and the new program,
  equal answers can both be a 422. Write for each kind of change how many steps were accepted and
  how many were refused.
- **Two builds.** Some tests exist only with `queue-rehearsal`, such as those of the jobs, and a
  plain `cargo check` does not see them. Run both Clippy commands from
  [CI](../.github/workflows/ci.yml).
- **Logs.** The target of a log line is the path of its module, so it changes with the move. Search
  for the old one.
- **Tests that notice nothing.** Before you trust a new test, break the code on purpose: drop a
  filter, turn an order around. If the test still passes, its rows are too alike.

### Jobs that call a service

A job has no answer to store. What counts is what it asks the service and what it leaves in
the database.

**Write the test on the old code**, as in [tests/jobs.rs](../api/crates/music/tests/jobs.rs).
It calls the functions that the server calls, such as `poll`, so it does not change when the
code behind them moves. A small server on this machine plays the service:
`outside::stand_in_at` sends the requests of the job there.

- **Store every request** in its order, with its query, its form and the token it came with.
  The token shows whether a renewed one is used.
- **Store every row** of every table that the jobs write, after each job and not only at the
  end. Leave out nothing because it looks dull: the history of the runs, the notifications
  and the time of the next try hold most of what a mistake changes.
- **Make it the same in every run.** Open what is encrypted, because each run encrypts anew.
  Write times as the distance to the start, and mark those that come from the clock: they are
  right only to the minute. Write one line for each request and row, and one line for a table
  that did not change, so that people can read the difference. Before you store the text, run
  the test with the clock moved: `scripts/at-time.sh jobs NAME`.
- **Commit it before anything moves**, with what the old code does, and never touch the stored
  file during the move. Only then a reviewer can trust that nothing changed.
- **Give each way to fail a situation of its own**: access that ends before and during a run,
  access that is refused, too many requests on a later page, an answer that makes no sense or
  leads somewhere else, two accounts of which the first fails, rows that have expired, and
  nobody to sync. Let something happen in the database in the middle, too: another process
  renews the token, or the person connects again. Always let one or two more jobs follow,
  because how the next run goes on is the hard part.
- **Lose the connection to the database** while the job saves something that exists only once.
  `Line` in [database/line.rs](../api/crates/platform/src/database/line.rs) stands between the
  job and the database, and cuts the next connection that says certain words. It does so before
  the database gets the last one, or after it has done the work and only the answer is missing.
  [kept_tokens.rs](../api/server/src/jobs/kept_tokens.rs) does both for renewed tokens, and lets
  another process do something meanwhile. A service tells it only what differs, as
  [strava/tokens.rs](../api/server/src/jobs/strava/tokens.rs) does.
- **Let the queue and Redis fail too**, if the job adds other jobs or keeps something there.
  `Faults` in [consumers/books.rs](../api/server/src/jobs/consumers/books.rs) breaks one thing
  for one job, from its start or from its first request on.
- **Run it in the queue rehearsal.** Add it to
  [queue-maintenance.sh](../scripts/queue-maintenance.sh) below the name of the feature, with
  `jobs_of` and `fixture-test.sh`. `jobs_of` runs the test twice, each time on a
  copy of the database, and one of them with `DATABASE_PREPARED_STATEMENTS=off`. Look there that
  nothing stays prepared. That finds a query that forgets the setting, also one in a helper of
  `platform` such as `prune`. Send what the test itself asks on that connection, such as
  `SET timezone`, with `persistent(false)`. Otherwise the test sees its own statement. For a
  feature crate, `api/parity/ci.sh` fails if nothing runs the test.

**Then break the old code on purpose**, once for each rule that you find while you read it, and
run the test each time. Music had 27 such mistakes, and the test missed five. Each showed a
situation that was too simple:

| The mistake that passed | Why | What helped |
| --- | --- | --- |
| Playlists in the wrong order | They came in the right order already | One of every kind, in the opposite order |
| A refused one is never asked again | Its time to wait never passed | SQL between two jobs that moves the time |
| A sync by hand waits like a scheduled one | Only the liked songs were waiting then | The same with a playlist |
| It begins again instead of going on | It stopped on page two, where both ask for the same pages | A stop on page three |
| A failed one is read twice in a run | Three failures ended the run before that | A single failure |

If the stored rows show a bug, keep it in the move. List each one in the pull request, with the
situation that holds it in place. Fix it afterwards in a pull request of its own, where the
stored file shows what changes.

**Sort it like this:**

| Part | Where |
| --- | --- |
| A trait in front of the service, what it can be asked for, and the errors that the job tells apart | `core/`, as in [spotify.rs](../api/crates/music/src/core/spotify.rs) |
| What to keep of an answer, what comes next, what the run reports | `core/`. Time and encryption come as arguments. Here the fields of the service have their names: which of them count is a rule. |
| The client, the addresses, and what each status means | `outbound/`, as in [spotify.rs](../api/crates/music/src/outbound/spotify.rs) |
| The types of the SQL answers, all in one file | `core/`, as in [answers.rs](../api/crates/music/src/core/answers.rs), because the rules and the job use them |
| The SQL functions | `outbound/`, as in [worker.rs](../api/crates/music/src/outbound/worker.rs) |
| The order of the steps, the pauses and the time limit | `inbound/jobs/`. A test with the trait and a paused clock needs no service and no database. |

**Give every SQL answer a type.** The [helpers](#the-parts-of-a-feature-crate) are the same as
for routes:

| The function returns | Call |
| --- | --- |
| `jsonb`, which can be `NULL` | `scalar` with `Option<Value>`, then `serde_json::from_value` into a struct |
| `SETOF uuid` | `scalar` and `fetch_all` |
| `boolean` | `scalar` with `bool`, and look at it. `command` only if `false` changes nothing for the job, see below. |
| `jsonb`, of which only `NULL` matters | Like the first, into `IgnoredAny` from `serde`. Never `command`. |

**Read the SQL before you ignore a `boolean`.** The type does not show what `false` means, so
look at each `RETURN` of the function:

- After `IF NOT FOUND`, or when a lease or a file does not match, `false` means that the turn is
  lost or nothing was saved. Most are of this kind, such as `kamille_worker_move_finish` and
  `kamille_worker_cover_save`. The job has to read it, so that it stops or counts a failure.
  `command` would report work that was never saved.
- `command` is right only if the job would do the same after `true` and after `false`.
  `kamille_worker_spotify_link` is such a case: `false` means that the attempt to connect is
  over, and the job has nothing left to do either way. Say so next to the call.

If a `RETURN` can also be `NULL`, use `Option<bool>`. The same goes for every other type: if
`false` or `NULL` tells the job something, it has to be read.

**A step that answers `NULL` has saved nothing**, because the run is over or the person has
connected again. So every step checks the answer, even if it needs nothing from it. `command`
would hide that, and the job would go on for a run that is no longer its own. This is the
easiest mistake to copy. In music two functions of the run take every step, and both fail on
`NULL`:

```rust
// The answer matters. Its type is in core/answers.rs.
let page: Page = self.step("page", json!({"playlist":id,"offset":offset,"entries":entries})).await?;
// The answer does not matter, but the turn does.
self.tell("refuse", json!({"playlist":id,"snapshot":snapshot})).await?;
```

**Save renewed tokens with `Saves`** from
[jobs/tokens.rs](../api/crates/platform/src/jobs/tokens.rs). A service may end the old refresh
token at once, so one failed save can cost the person the connection. `save` repeats one try for
45 seconds. Four rules come with it:

- **The run ends after its save.** The save goes on when the time limit of the job is over, but
  the database takes the tokens only for a run that is still open. So make the `Saves` outside
  of the time limit, and `close` it before you record the end, also after an error. What records
  the end takes the `Ended` that `close` gives, and the id of the run from it, as `end` does in
  [worker.rs](../api/crates/music/src/outbound/worker.rs). This reminds you, but it is no proof:
  a second `Saves` for the same run knows nothing of the first. A run that has asked for no
  tokens ends with `Saves::none`. Look at each use of that in a review. A save can take 66
  seconds after the time limit, so the lease of the job has to last that long.
- **Hand over the lock.** Some jobs keep the account locked in a transaction while they ask the
  service. If such a job waited for a save that needs the same lock, both would wait. So it reads
  the tokens with `Locked::read` and gives that to `save`. The first try saves the tokens in the
  same transaction and commits, and the lock holds without a gap until then. Only when that
  fails, usually because the connection is gone and the lock with it, each later try begins a
  short transaction of its own. What else the first transaction had changed would be lost then,
  although the tokens are saved. So nothing but that one statement can run in it. The statement
  itself must not change anything.
- **Never write over newer tokens.** The SQL function replaces only the tokens that were read,
  which it knows by the `iv` of the access token. If it changes nothing, the try reads again and
  lets `Saved::compare` decide, as `renew` does in the same file: an earlier try has saved these
  tokens and only its answer got lost, another process has newer ones, or the database does not
  take them any more. The log has a line for the last one, because the tokens are lost then.
  Two services are exceptions until a migration changes them, and neither has a step that reads
  again. The SQL function of GitHub checks the run and not the old tokens. That does no harm:
  each account has one open run, nothing else renews its tokens, and a second try writes the same
  ones again. Only a try that was given up could still come after a second renewal in the same
  run. So a run whose save needed another try does not renew again, and fails instead. That of
  Google Calendar compares the encrypted refresh token and not the `iv`.
- **Need no second connection.** All jobs share two. A run that waits for its save does nothing
  else, and a job that renews the tokens of several accounts takes one after the other. Never
  start several saves at once, and never hold a transaction or a connection while you wait for
  `save` or `close`.

**A request cannot wait for 66 seconds.** Book searches renew tokens while a person waits, and
Hardcover ends the whole connection when it gets a used refresh token again.
[renewal.rs](../api/server/src/jobs/hardcover/renewal.rs) shows how that works:

- The renewal is a task of its own, from the question to the save. It goes on when the person
  closes the page.
- The request waits for the save for three seconds at most, and then uses the new token, which
  works already. A job waits for the save before it ends.
- Until the save is over, the new token is in memory for everybody in this process who needs it, so
  nobody sends the old one again. It is found only under the person, the connection and the old
  token that the database has at that moment. So a new connection never gets a token of the old
  one. It is never in a log or an error, and it is gone when the save is over.
- If the person disconnects before the save is over, the database no longer takes the new token.
  The disconnect knew only the old one, so the task asks Hardcover once to end the new one. It
  does not if the person has connected again, or if the tries ended only with errors.
- When the program stops, it waits for open renewals until 35 seconds after the signal. Then none
  can begin any more.
- Another process does not see that memory. A crash loses it, and so does a stop while the
  database is away for longer. If the old token is sent while the database still has it, Hardcover
  ends the connection, and the person has to connect again. Only a change in SQL can prevent that
  for two processes.
- Searches of several people can save at the same time, which a job never does. So no renewal
  begins while 500 are open. Then a search that needs one answers 429 and asks the person to try
  again in a minute. Nothing is lost, because the old token was not sent.

**Record the end of a run with `record`** from
[jobs/ends.rs](../api/crates/platform/src/jobs/ends.rs). If a single try fails because the
database is busy, people see the sync as running, and no other can begin for 15 minutes. `record`
repeats it like a save of tokens, for 66 seconds at most. It takes the `Ended` of the `Saves` and
gives the id of the run to each try, so no job can record its end while a save is open. A job that
renews no tokens has `Saves::none`. A job with both needs 2:12 between its time limit and the end
of its lease, and nothing else of that kind may come there. The sync of
[GitHub](../api/server/src/jobs/github/sync.rs) uses it, and the others still try once. A try
can find the run over because an earlier one has recorded it. `Perhaps` says so, and then the
job does what comes after the end.

To change one of the others: look at its time limit first, and make it shorter if 2:12 do not fit.
Give `record` what `close` returns, take the id of the run only from its try, and answer `None`
when the SQL function knows no such run. Then decide what the job still does after `Perhaps`.

**Save a new connection with `connect`** from the same file. The code that a person brings back
from a service works once. If the save fails, they have to begin again. `connect` repeats it for
15 seconds, but not for longer than the person waits. They wait 33 seconds from their request, and
the request can be 20 seconds old when a worker gets it. So ask `waits_until` as soon as you have
the request. They also wait when the database does not answer them meanwhile.

- The SQL function has to answer `NULL` or `false` when the request is not open any more. Then a
  second try after a lost answer changes nothing. That of GitHub answers nothing at all. It is
  safe too, as it also changes nothing then, but `Perhaps` never comes for it.
- After `Perhaps` the connection is most likely saved, but what the function answered is lost. For
  Strava and WHOOP that can be the tokens of an account that was connected before.
- One loop takes one request at a time, and Hardcover and Todoist share one. So do not repeat for
  longer than 15 seconds: a request that waits for more than 20 is not taken any more.
- If every try fails, nobody asks the service to end the new access. The person can remove it there
  or connect again.

**The answer comes after the change is saved.** If a claim or the start of a run does not fit
its type, the job is gone or the run stays open, and nobody does the work. So only what the job
cannot do without is required there. Read the SQL for each field:

- A comparison with an empty column is `null` and not `false`, so it is an `Option<bool>`.
- `jsonb_object_agg` without rows is `null` and not `{}`. `jsonb_agg` is the same, unless
  `coalesce` is around it.
- Some functions answer `{}` when there is nothing to say. Give the fields a default.
- A default alone does not accept `null`. `or_empty` in `answers.rs` does both.
- What the job itself stored earlier, such as where to go on, may come from an older version.
  Keep that as JSON in a type that reads each part with a default, and never refuse it.
- A time that only goes back to the database stays text. Parsing it can lose digits.

**Keep errors of the database apart from those of the service** in new code. Music has one
`Unavailable` for both, as before the move. So it cannot tell a database that was busy for
three seconds from a service that is down, and treats both like a playlist that failed.

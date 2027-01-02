# Settings

This page lists every environment variable that the API, its commands, the
web build and the web container read. CI compares it with the code, so a
missing or outdated entry fails [the check](#how-this-list-stays-complete).

## Where a setting belongs

With Compose there are two files next to `compose.yaml`. **A setting in the
wrong file is ignored without a message.**

| Where | Meaning |
| --- | --- |
| `.env` | Compose reads this file and passes on only the names that `compose.yaml` mentions. `scripts/configure.sh` creates it |
| `.env.integrations` | The API reads this file directly. You create it from the [example](../.env.integrations.example) |
| Fixed | `compose.yaml` sets the value, and that wins over both files. Set it yourself only without Compose |
| Command | Only for the [migration command](self-hosting.md#update-the-database-before-a-deploy) of an installation without Compose |
| Build | Set it while building the website, not when running it |

Create the second file once. `cp -n` keeps an existing one.

```sh
cp -n .env.integrations.example .env.integrations
chmod 600 .env.integrations
```

Apply a change with `docker compose up -d --force-recreate api`, or with
`docker compose up -d` after a change in `.env`. Without Compose, set the
variables in the environment of the API process, whatever the file named here.

"Stops" below means that the API writes the quoted message to its log and
exits. Docker then keeps restarting it. Look at `docker compose logs api`.
"Required" describes the Compose installation. Without Compose, the API also
needs [the values marked Fixed](#without-compose).

"Default" is what the program itself uses if the variable is not set. A
default that `compose.yaml` gives is marked "Compose:". "Without:" then says
what happens if the variable is not set and you do not use Compose. If there is
no "Without:", only Compose reads the variable.

## Address and access

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `KAMILLE_PUBLIC_ORIGIN` | `.env` | Yes | None. `configure.sh` writes `http://localhost:8080` | The [address people open](origins.md). HTTPS, or one of the two local addresses. Another form stops the API with `invalid KAMILLE_PUBLIC_ORIGIN` |
| `KAMILLE_LOCAL_HTTP` | `.env` | No | Compose: `0`. Without: the same | `1` allows `http://localhost:8080` and `http://127.0.0.1:8080`, nothing else. A value that does not fit the address, or `1` together with a trusted proxy, stops the API |
| `KAMILLE_REGISTRATION` | `.env` | No | Compose: `open`. Without: the same | `closed` [closes registration](cli.md#public-registration). Another value stops the API with `KAMILLE_REGISTRATION must be open or closed` |
| `KAMILLE_API_ORIGIN` | `.env.integrations` | No | The public origin | HTTPS origin of a [separate API host](origins.md#static-site-with-a-separate-api). Another form stops the API |
| `KAMILLE_LEGACY_MCP` | `.env.integrations` | No | Off | `1` keeps an [old MCP address](origins.md#migrating-an-existing-mcp-endpoint) working. Anything else is off |

## Proxies and the web container

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `KAMILLE_WEB_PORT` | `.env` | No | Compose: `8080` | Port on this machine that your TLS proxy forwards to. Change it if 8080 is taken. With `KAMILLE_LOCAL_HTTP=1` it must stay 8080, or people cannot sign in. Docker reports a port that is in use |
| `KAMILLE_WEB_TRUSTED_PROXIES` | `.env` | No | Compose: empty. Without: the same | Addresses or CIDR ranges of [your TLS proxy](self-hosting.md#behind-a-tls-proxy), separated by spaces. The web container does not start with anything else, such as commas. If it is missing behind a proxy, all visitors share one address and its limits |
| `KAMILLE_HSTS` | `.env` | No | Compose: `max-age=31536000`. Without: the same | [HTTPS rule for browsers](self-hosting.md#https-only-in-browsers). The web container does not start with another form |
| `KAMILLE_STORAGE_ORIGIN` | `.env` | No | Compose: `https:`. Without: the same | [Where browsers may upload](origins.md#storage-origin). The web container does not start with another form. With the wrong address, uploads fail |
| `KAMILLE_WEB_NETWORK` | `.env` | No | Compose: `172.16.83` | First three numbers of the [private `front` network](self-hosting.md#behind-a-tls-proxy). Docker refuses a range that is in use |
| `KAMILLE_API_TRUSTED_PROXIES` | `.env.integrations` | No | Compose: the web container over HTTPS, otherwise none. Without: none | CIDR ranges that may name the visitor in `X-Real-IP`, separated by commas. Leave it unset with Compose. An invalid range stops the API |
| `KAMILLE_API_CLOUDFLARE_PROXIES` | `.env.integrations` | No | None | **Do not set this with Compose.** Visitors who come through Cloudflare can then get only error 400. [When it may be used](#visitors-through-cloudflare). Without the setting above, or with an invalid range, the API stops |
| `KAMILLE_EDGE_SECRET` | `.env.integrations` | No | None | 64 hexadecimal digits shared with your own edge service, which sends them as `X-Kamille-Edge` and the visitor as `X-Kamille-Client`. Cannot be combined with trusted proxies. Another form stops the API. The web container removes both headers, so this does not work behind it |

### Visitors through Cloudflare

`KAMILLE_API_CLOUDFLARE_PROXIES` cannot work with Compose. It tells the API to
read `CF-Connecting-IP` when the address in `X-Real-IP` belongs to Cloudflare.
The web container removes `CF-Connecting-IP`, because visitors can send it
too. The API then answers every such request with 400, except `/readyz`, so
the installation still looks healthy.

With Compose, let your TLS proxy find the visitor's address. It takes it from
`CF-Connecting-IP`, but only if Cloudflare sent the request, and keeps
[replacing `X-Forwarded-For`](self-hosting.md#behind-a-tls-proxy).
`KAMILLE_WEB_TRUSTED_PROXIES` still names only your proxy.

| Proxy | Setting |
| --- | --- |
| nginx | `set_real_ip_from <range>;` for each of Cloudflare's ranges and `real_ip_header CF-Connecting-IP;`. `$remote_addr` is then the visitor. nginx needs its real IP module, which `nginx -V` shows as `--with-http_realip_module` |
| Caddy | In the global options, inside `servers`: `trusted_proxies static <ranges>` and `client_ip_headers CF-Connecting-IP`. Inside `reverse_proxy`: `header_up X-Forwarded-For {client_ip}` |

List **all** of [Cloudflare's ranges](https://www.cloudflare.com/ips/) and check
them from time to time. Visitors who come through a range that is missing share
one address and its limits.

Use the variable only if a proxy of your own connects directly to the API,
without the web container, and all of this is true:

- The proxy's address is in `KAMILLE_API_TRUSTED_PROXIES`.
- It sets `X-Real-IP` to the address that connected to it, which is Cloudflare's.
- It passes on `CF-Connecting-IP` from Cloudflare.

## Images and memory

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `KAMILLE_API_IMAGE` | `.env` | No | Compose: `kamille-local-api:dev` | Image of the API and its commands. Set both images to the [same release](releasing.md#run-a-published-revision) |
| `KAMILLE_WEB_IMAGE` | `.env` | No | Compose: `kamille-local-web:dev` | Image of the website |
| `KAMILLE_API_MEMORY` | `.env` | No | Compose: `1g` | [Memory limit](self-hosting.md#memory-limits) of the API. Too little makes Docker stop it during picture uploads or imports |
| `KAMILLE_WEB_MEMORY` | `.env` | No | Compose: `512m` | Memory limit of the web container |

## Secrets and passwords

`scripts/configure.sh` creates all of these. [Back them up](backup.md). Use
only letters and digits in the passwords, because they become part of
connection addresses.

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `BETTER_AUTH_SECRET` | `.env` | Yes | None | Signs sessions. At least 32 bytes, or the API stops. A new value signs everyone out |
| `INTEGRATIONS_KMS_KEY` | `.env` | Yes | None | Encrypts people's connections. Standard base64 of 32 random bytes, or the API stops with `missing integration encryption key`. With a new value, people have to [connect again](integrations.md#before-you-start) |
| `POSTGRES_PASSWORD` | `.env` | Yes | None | Password of the database owner. It counts only when the database is created. A later change here locks the migration out |
| `DB_READER_PASSWORD`, `DB_WRITER_PASSWORD`, `DB_AUTH_PASSWORD`, `DB_JOBS_PASSWORD`, `DB_PUSH_PASSWORD` | `.env` | Yes | None | Passwords of the five restricted logins. The `migrate` job sets them again on every `docker compose up` |
| `REDIS_PASSWORD` | `.env` | Yes | None | Password of the queues |
| `MINIO_ROOT_PASSWORD` | `.env` | Yes | None | Password of the storage owner. The API never gets it |
| `S3_SECRET_ACCESS_KEY` | `.env` | Yes | None | Password of the API's storage login |

## Email

See [email and privacy contacts](origins.md#email-and-privacy-contacts). Apart
from `off`, a mode needs all of the values here except the allowlist. If one
is missing, the API stops with a message that names it.

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `EMAIL_DELIVERY` | `.env` | No | Compose: `off`. Without: none, and the API stops with `set explicit worker EMAIL_DELIVERY mode` | `off`, `allowlist` or `live`. Another value stops the API with `invalid EMAIL_DELIVERY` |
| `EMAIL_FROM` | `.env.integrations` | For email | None | Sender, for example `Kamille <mail@kamille.example.org>` |
| `CLOUDFLARE_ACCOUNT_ID`, `CLOUDFLARE_EMAIL_API_TOKEN` | `.env.integrations` | For email | None | Your Cloudflare account. With wrong values nothing arrives |
| `EMAIL_ALLOWLIST` | `.env.integrations` | No | Empty | Addresses and domains that may get email in the `allowlist` mode, separated by commas. Empty means nobody |
| `PROBLEM_ALERTS_EMAIL` | `.env.integrations` | No | Off, or on with `NODE_ENV=production` | `on` or `off`. Emails verified administrators when a background job fails. Works only with `live` |
| `SUMMARY_EMAIL_CRON_SECRET` | `.env.integrations` | No | None | Only for an [outside scheduler](rust-jobs.md#standalone-deployment). Without it that address answers 503. The built-in schedule does not need it |

## Mobile push

This needs an app of your own and its Apple keys. See
[background jobs](rust-jobs.md#notifications-summaries-and-apns).

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `KAMILLE_RUST_PUSH` | `.env` | No | Compose: `0`. Without: `0` | `1` sends push messages. Then the four values below must be right, or the API stops with `invalid push credentials`. With `0`, or without this setting, they must not be set, or it stops too |
| `APNS_TEAM_ID`, `APNS_BUNDLE_ID`, `APNS_KEY_ID`, `APNS_KEY` | `.env.integrations` | For push | None | Your Apple team, app, key ID and private key. Write the key on one line with `\n` for each line break |
| `APNS_SANDBOX_KEY_ID`, `APNS_SANDBOX_KEY` | `.env.integrations` | No | The key above | A separate key for Apple's sandbox. Set both or neither |

## Connected services

The [integration guide](integrations.md) says how to get each value. A service
with a missing value is hidden. Wrong credentials show up when someone
connects.

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `GITHUB_APP_CLIENT_ID`, `GITHUB_APP_CLIENT_SECRET`, `GITHUB_APP_SLUG` | `.env.integrations` | For [GitHub](integrations.md#github) | None | Your GitHub App. An invalid slug hides the service |
| `GOOGLE_CALENDAR_CLIENT_ID`, `GOOGLE_CALENDAR_CLIENT_SECRET` | `.env.integrations` | For [Google Calendar](integrations.md#google-calendar) | None | Your OAuth client |
| `GOOGLE_CLIENT_ID`, `GOOGLE_CLIENT_SECRET` | `.env.integrations` | No | None | Older names, used only if the pair above is incomplete |
| `HARDCOVER_CLIENT_ID`, `HARDCOVER_CLIENT_SECRET` | `.env.integrations` | For [Hardcover](integrations.md#hardcover) | None | Your OAuth app |
| `SPOTIFY_CLIENT_ID`, `SPOTIFY_CLIENT_SECRET` | `.env.integrations` | For [Spotify](integrations.md#spotify) | None | Your app |
| `SPOTIFY_RETENTION_DAYS` | `.env.integrations` | No | `30` | Days to keep Spotify data, from 1 to 183. Another value stops the API with a message that names the setting |
| `SPOTIFY_INSIGHTS` | `.env.integrations` | No | On | `off` hides the listening insights. Anything else leaves them on |
| `STRAVA_CLIENT_ID`, `STRAVA_CLIENT_SECRET` | `.env.integrations` | For [Strava](integrations.md#strava) | None | Your application |
| `STRAVA_WEBHOOK_VERIFY_TOKEN`, `STRAVA_WEBHOOK_SUBSCRIPTION_ID` | `.env.integrations` | For the [webhook](integrations.md#strava-webhook) | None | Without either, Kamille ignores Strava's events |
| `TODOIST_CLIENT_ID`, `TODOIST_CLIENT_SECRET` | `.env.integrations` | For [Todoist](integrations.md#todoist) | None | Your app. The secret also checks the webhook |
| `WHOOP_CLIENT_ID`, `WHOOP_CLIENT_SECRET` | `.env.integrations` | For [Whoop](integrations.md#whoop) | None | Your app |

## Films, books and food

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `TMDB_API_READ_ACCESS_TOKEN` | `.env.integrations` | This or the key, for [films and TV](integrations.md#films-and-tv-tmdb) | None | Without it and without the key below, search finds only stored titles |
| `TMDB_API_KEY` | `.env.integrations` | No | None | Older key, used for everything if the token is missing |
| `HARDCOVER_CATALOG_TOKEN` | `.env.integrations` | No | None | [Book search](integrations.md#shared-book-search) for people without a Hardcover connection |
| `USDA_FDC_API_KEY` | `.env.integrations` | No | `DEMO_KEY` | [Food search](integrations.md#food-data) at USDA. The default has low limits. If USDA refuses the key, only the other sources answer |
| `KAMILLE_RUST_PICTURES` | `.env` | No | Compose: `0`. Without: `0` | `1` looks up [product pictures](rust-jobs.md#pictures-and-catalogue-maintenance). Another value stops the API with `set KAMILLE_RUST_PICTURES to 0 or 1` |

## Catalogue worker

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `MEDIA_CATALOG_HARDCOVER_DAILY`, `MEDIA_CATALOG_TMDB_DAILY`, `MEDIA_CATALOG_COVERS_DAILY` | `.env.integrations` | No | Off | Requests per day of the [catalogue worker](media-catalog.md#enable-and-stop-the-worker), from 1 to 720. Any other value turns that part off without a message |

## Limits and tuning

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `MAX_UPLOAD_MB` | `.env.integrations` | No | `10` | Largest picture for profiles and other general uploads. It can only lower the limit. An invalid value means 10 |
| `IMG_MAX_DECODE_PIXELS` | `.env.integrations` | No | `40000000` | Largest picture in pixels. An invalid value means the default. Use it to lower the limit, because another fixed limit on the decoded size stays in place |
| `KAMILLE_API_WRITER_CONNECTIONS` | `.env.integrations` | No | `5` | Database connections for changes, from 1 to 100. Another value stops the API |
| `KAMILLE_API_WRITER_PAUSED` | `.env.integrations` | No | `0` | `1` starts an API that [saves nothing](#a-server-that-saves-nothing), whatever else is set. A value other than `0` or `1` stops the API |
| `DATABASE_PREPARED_STATEMENTS` | `.env.integrations` | No | On | `off`, `0`, `false` or `no` for a connection pooler that cannot keep prepared statements. Anything else leaves them on. Only reading and saving data in the API follows this today, not yet the background jobs and sign-in. So a database behind such a pooler is not supported yet |
| `TZ` | `.env.integrations` | No | UTC | Time zone for people whose own zone Kamille does not know, for example `Europe/Berlin`. Use a name from the time zone database |
| `NODE_ENV` | `.env.integrations` | No | None | `production` only turns `PROBLEM_ALERTS_EMAIL` on by default |

### A server that saves nothing

`KAMILLE_API_WRITER_PAUSED=1` is for a time when nothing may change, such as
before a move. It works with Compose too. Nothing else has to change for it.

- People stay signed in, can sign in, and can read. Every change is refused
  with status 503. That includes deleting an account.
- No background job runs: no sync, no email or push message, no clean-up. They
  go on when the server can save again.
- Some pages need to save something before they can show it. They answer 503
  too, for example a weekly check-in that is due, or a list that needs
  pictures of people. AI assistants get 503 for every call.
- `GET /readyz` answers 200. It only checks the databases then.
- **Sign-in has a database login of its own, so these still change:**
  - Someone can change their password, or reset it with a link from an email,
    and change or confirm their email address.
  - A new password or email address also ends their other sessions and the
    access of every AI assistant. They have to connect those again.
  - Someone can sign out, end their other sessions or, if registration is open,
    create an account.
  - The time at which someone was last there is saved.
- **It can still ask other services**, for what someone looks up and for
  sign-in. It sends nothing else.

| Service | When |
| --- | --- |
| USDA FoodData Central, Open Food Facts | Someone searches for a food or opens one that is not saved here |
| Open-Meteo | Someone searches for a place for the weather |
| Cloudflare | An email for sign-in, such as a code, if `EMAIL_DELIVERY` is not `off` |

The log says at the start that nothing is saved. Without this setting, an API
that has no login for changes stops instead, so a forgotten setting cannot
make such a server.

## Labels for monitoring

The API writes its state to Redis every 30 seconds. These values only change
what it writes there.

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `APP_VERSION`, `OTEL_SERVICE_VERSION`, `GIT_SHA_SHORT`, `RAILWAY_GIT_COMMIT_SHA` | `.env.integrations` | No | None | Version label. The first one that is not empty counts, cut to 12 characters |
| `MEMORY_LIMIT_MB` | `.env.integrations` | No | The container's limit | Memory limit to report. It limits nothing |
| `RAILWAY_ENVIRONMENT_ID` | `.env.integrations` | No | None | Some hosting platforms set it. The API then refuses `KAMILLE_LOCAL_HTTP=1` |

## Without Compose

`compose.yaml` sets these. For another set-up, see
[background jobs](rust-jobs.md#standalone-deployment) and the
[database logins](../api/README.md#migrations-and-database-access). A
connection address that is missing or does not work stops the API with a
message that names the connection, such as `missing DATABASE_URL` or
`auth database unavailable`. When the API starts, it keeps trying each
login for about ten seconds if the database is busy or restarting. One try gets
at most five seconds, and the log gives the reason for each failed try. A wrong
password or unexpected rights stop the API at once. If every step of a start is
slow in turn, background jobs included, it can take about two minutes.

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `DATABASE_URL`, `KAMILLE_AUTH_DATABASE_URL` | Fixed | Yes | None | Database logins for reading and for accounts. A login with more or fewer rights than expected stops the API |
| `KAMILLE_API_WRITE_DATABASE_URL` | Fixed | Yes | None | Database login for changes. Without it the API stops, unless `KAMILLE_API_WRITER_PAUSED=1` says that it must not save |
| `KAMILLE_JOBS_DATABASE_URL`, `KAMILLE_PUSH_DATABASE_URL` | Fixed | Yes | None | Database logins of the background jobs. The second one is needed without push too |
| `REDIS_URL` | Fixed | Yes | None | Queues. Must start with `redis://` or `rediss://` |
| `KAMILLE_API_BIND` | Fixed | No | `127.0.0.1`, and `::` in the image | Address to listen on. A wrong one stops the API with `cannot bind PORT` |
| `PORT` | Fixed | No | `8080` | Port to listen on. Not a number: `invalid PORT` |
| `KAMILLE_API_MODE` | Fixed | No | None | Left over from older versions. Only `public` is accepted |
| `KAMILLE_STANDALONE`, `KAMILLE_RUST_JOBS`, `KAMILLE_RUST_BOOK_IMPORTS`, `KAMILLE_RUST_LETTERBOXD`, `KAMILLE_RUST_TODOIST`, `KAMILLE_RUST_HARDCOVER`, `KAMILLE_RUST_HEVY_EXPORT`, `KAMILLE_RUST_GITHUB_SYNC` | `.env.integrations` | No | None | Left over from older versions, where they turned on background jobs. They have no effect, and the log names those that are set. See [updating](self-hosting.md#updating-to-jobs-that-always-run) before you remove them |
| `S3_ENDPOINT`, `S3_REGION`, `S3_BUCKET`, `S3_ACCESS_KEY_ID` | Fixed | Yes | None | [File storage](#other-file-storage). The API stops without it. Uploads fail with wrong values |
| `KAMILLE_STORAGE_PROXY` | Fixed | No | Off | `1` serves files through the web container. It works only with the storage in `compose.yaml` |
| `S3_PUBLIC_BASE_URL` | `.env.integrations` | No | None | Public address of the bucket, for book covers and shared pictures. A wrong address shows broken pictures. Leave it unset with Compose, whose bucket is private |

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `KAMILLE_MIGRATION_DATABASE_URL` | Fixed | For migrations and account commands | None | Login of the database owner. Never give it to the running API |
| `KAMILLE_JOBS_ROLE` | Command | No | `km_jobs` | Existing login of the job workers |
| `KAMILLE_PUSH_ROLE` | Command | No | `km_push` | Existing login of the push worker. The two must differ |
| `KAMILLE_MIGRATION_LOCK_SECONDS` | Command | No | `60` | Longest wait for another migration |

### Other file storage

The shipped `compose.yaml` works only with its own storage service. It fixes
the storage address, the bucket and `KAMILLE_STORAGE_PROXY=1`, so values in
`.env.integrations` have no effect. With another S3 service you need your own
Compose override or a set-up without Compose, with `KAMILLE_STORAGE_PROXY=0`
and an `https://` address in `S3_ENDPOINT`. The project does not test this.

## Accounts from an older version

A new installation needs none of these.

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `APPLE_CLIENT_ID`, `APPLE_CLIENT_SECRET`, `APPLE_APP_BUNDLE_ID`, `APPLE_APP_CLIENT_SECRET` | `.env.integrations` | No | None | Let the API end an old Apple sign-in at Apple when its account is deleted |
| `BETTER_AUTH_SECRETS` | `.env.integrations` | No | None | Earlier signing secrets, needed to read some of those Apple tokens |
| `KAMILLE_API_SECRET`, `KAMILLE_API_WRITE_SECRET`, `KAMILLE_AUTH_GATEWAY_SECRET` | `.env.integrations` | No | None | No longer used. The API stops if one of them equals `BETTER_AUTH_SECRET` |

## Website build

The images need none of these. They are for a
[separately hosted website](spa-build.md#static-site-for-a-separate-api). An
invalid address, commit or HTTPS rule fails the build. Everything in a build is public, so never add a
secret.

| Variable | Where | Required | Default | What it does, and what a wrong value does |
| --- | --- | --- | --- | --- |
| `VITE_KAMILLE_API_ORIGIN` | Build | For a separate API | The site itself | HTTPS origin of the API |
| `VITE_KAMILLE_ADMIN_ORIGIN` | Build | No | None | Origin of a separate admin site, which is not part of this repository. Needs the API origin |
| `VITE_KAMILLE_STORAGE_ORIGIN` | Build | No | Any HTTPS host | [Where browsers may upload](origins.md#storage-origin) |
| `VITE_KAMILLE_HSTS` | Build | No | `max-age=31536000` | [HTTPS rule for browsers](self-hosting.md#https-only-in-browsers) |
| `VITE_KAMILLE_LEGACY_MCP` | Build | No | Off | `1` shows people how to reconnect an [old MCP address](origins.md#migrating-an-existing-mcp-endpoint) |
| `VITE_KAMILLE_REVISION` | Build | No | None | Full Git commit for the **Source code** link. Without it the link opens the repository |

## How this list stays complete

`python3 scripts/settings.py` collects the names from the Rust and web
sources, `compose.yaml` and the web container's files. It fails if one is
missing here and prints the row to add. It also fails if nothing reads a name
listed here, or if the column "Where", a required value or a "Compose:" default
differs from `compose.yaml`. It also compares the
[example file](../.env.integrations.example) with this page. It cannot check
the descriptions or the defaults of the programs.

Some libraries in the API read common variables themselves, such as
`HTTPS_PROXY`. They are not listed and the project does not test them. The
script itself names the few variables that only developers of Kamille use.

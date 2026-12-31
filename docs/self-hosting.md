# Hosting Kamille

The [quick start](../README.md#try-it-locally) builds both application images
from source. Use a dedicated Compose project and start from an empty database.
The migration command understands this repository's SQLx history only.

## What starts

- Only the web listener is published, on `127.0.0.1:8080`. Caddy serves
  the SPA, forwards API requests to Rust and routes signed file requests to
  the dedicated MinIO bucket. The browser uses one origin.
- PostgreSQL 16 stores accounts and app records. Redis 7.2 persists queues.
  The Rust API runs the scheduler and consumers in the same process.
- The storage volume, bucket setup and migration jobs finish and exit.
  Exit code 0 is expected. Migration applies the SQL files, syncs the
  exercise catalog and provisions separate database roles. The account CLI
  runs on demand with owner permissions. Only trusted operators should have
  access to it, Docker or either environment file.

If startup fails, check `docker compose ps -a`, then inspect logs for just
the failed service locally. Avoid publishing logs, container inspection
output, signed URLs or expanded Compose configuration. A successful
`/readyz` returns HTTP 200 with no body. Sign in and check an upload, too.

## Network and registration

Keep local HTTP on loopback. For external access, put a TLS reverse proxy on
the same host in front of `127.0.0.1:8080`. Accept only your chosen hostname,
preserve the original Host, path, query, request body and content headers,
and disable caching of API and signed file responses. Support streaming and
uploads up to 10 MiB. Do not publish the API, data services or storage console.

Edit the existing keys in `.env` before starting the public listener.

```dotenv
KAMILLE_PUBLIC_ORIGIN=https://journal.example.org
KAMILLE_LOCAL_HTTP=0
# Only if your proxy replaces X-Forwarded-For. See "Behind a TLS proxy" below.
# KAMILLE_WEB_TRUSTED_PROXIES=172.16.83.1
KAMILLE_REGISTRATION=closed
EMAIL_DELIVERY=off
```

`KAMILLE_WEB_TRUSTED_PROXIES` tells Kamille which proxy to ask for each
visitor's address. **Set it only after the proxy
[replaces the header](#behind-a-tls-proxy)** that visitors can also send.

Use your own domain. A closed installation accepts accounts created by the
[operator CLI](cli.md). To allow self-signup, set up [Cloudflare delivery](origins.md#email-and-privacy-contacts),
set registration to `open`, recreate the API and check
`docker compose run --rm cli registrations status`. There is no SMTP fallback.

Store optional API settings in a private `.env.integrations` file next to
`compose.yaml`. Keep it outside source control and restrict it to the owner.
The [settings reference](configuration.md) says which file each setting belongs
in. In the wrong one it has no effect.
Run `docker compose up -d --build` after changes. Shell variables take
precedence over Compose's .env file. Use a clean shell without unrelated
service credentials.

### Behind a TLS proxy

Kamille counts sign-ins and other limited requests per address and shows
the address in new-device emails. Your TLS proxy has to pass the visitor's
address on, and Kamille has to know which proxy to believe.

1. Have the proxy replace `X-Forwarded-For` with the address it sees.
   Visitors can send this header themselves, and nginx passes it on unchanged
   unless you add its line.

   | Proxy | Setting |
   | --- | --- |
   | nginx, next to `proxy_pass` | `proxy_set_header X-Forwarded-For $remote_addr;` |
   | Caddy, inside `reverse_proxy` | `header_up X-Forwarded-For {remote_host}` |

   In nginx, a `location` with a `proxy_set_header` line ignores all such lines
   from the `server` and `http` levels. Repeat the ones you need, such as
   `Host`, in that `location`.

2. Set `KAMILLE_WEB_TRUSTED_PROXIES` in `.env` to the proxy's address as the
   web container sees it. A proxy on the same host arrives from
   `172.16.83.1`. Separate several addresses or CIDR ranges with spaces. If a
   CDN sits in front of your proxy and the proxy extends the header, list the
   CDN's ranges too.
3. Run `docker compose up -d`, sign in through your public address and check
   the address of the newest session.

```sh
docker compose exec db psql -U postgres -d kamille -Atc \
  'SELECT ip_address FROM public.session ORDER BY created_at DESC LIMIT 1'
```

This should be your own address. IPv6 addresses are shortened to their /64
network. If it is the proxy's address, use that value in step 2. Some
Docker setups, such as rootless Docker, use a different one.

The setting is empty by default. The web container then ignores
`X-Forwarded-For` and passes on the address that connected to it. Without a
proxy that is the visitor, and with one it is the proxy. List only proxies
you run or rely on. Local HTTP on `localhost` needs no setting.

The API accepts visitor addresses only from the web container. For this,
Compose gives that container the fixed address `172.16.83.2` in a small
network named `front`. If `172.16.83.0/28` is in use on your host, set the
first three numbers of another private network, for example
`KAMILLE_WEB_NETWORK=10.83.16`. Run `docker compose down` before you change
it, because some Compose versions keep an existing network as it is. The
proxy on the host then arrives from `10.83.16.1`. A proxy that runs in its
own container can join `front` with a fixed address from 3 to 7 and forward
to `web:80`.

### HTTPS only in browsers

Pages tell browsers to use only HTTPS for your host for one year, with the
`Strict-Transport-Security` header. The default is `max-age=31536000` and
leaves your other subdomains alone. If every subdomain of the host uses
HTTPS, you can include them in `.env`. The web container does not start with
a value in another form.

```dotenv
KAMILLE_HSTS=max-age=31536000; includeSubDomains
```

Add `; preload` only if you want browsers to ship with this rule for your
domain. Leaving their list takes months. A
[separately hosted site](spa-build.md#static-site-for-a-separate-api) uses a
build variable for the same choice.

### Memory limits

Docker restarts the API when it uses more than 1 GiB and the web container
when it uses more than 512 MiB, which leaves the rest of the host to the
database. The defaults are meant for a small installation, with room for
picture uploads and imports. Change them in `.env`, for example on a host
with little memory or for many users. If the host has swap, a container can
use the same amount again there before it is stopped.

```dotenv
KAMILLE_API_MEMORY=2g
KAMILLE_WEB_MEMORY=512m
```

PostgreSQL, Redis and the file storage have no limit, because stopping them
in the middle of a write is worse than using more memory. If you want one,
add `mem_limit` to the service in a `compose.override.yaml` file.

## External requests

Configure only the [integrations](integrations.md) you intend to use. The
default installation needs no shared OAuth credentials. Each person can
supply a Hevy key. Mail and mobile push delivery are off. Automatic food
picture lookup and product picture selection are off. To enable them set
`KAMILLE_RUST_PICTURES=1` in `.env`. This allows the server to send product
names and barcodes to Open Food Facts. Personal image uploads work either way.

Even without connected accounts, explicit catalog and weather searches,
external artwork and map tiles can contact other services. Check
[provider terms and credits](../THIRD_PARTY_NOTICES.md) and tell users how
to contact you, how the server handles backups, and which services you enable.

## Updates and recovery

1. Stop incoming use. From the installation directory run `docker compose down`
   to stop writers and keep the volumes. **Do not add `-v`**. Keep the same
   directory or Compose project name on every start.
2. [Back up](backup.md) the database, uploaded files, queues, configuration
   files and version. Keep the backup encrypted, and
   [try restoring it](backup.md#try-a-restore) before you rely on it. Retain
   the `chunks` volume for tabs still using earlier versions.
3. Check out the intended release. Build both images with the quick-start
   build command, or use [matching registry images](releasing.md). Run
   `docker compose up -d --build`. Check the one-shot jobs, readiness, sign-in,
   a saved entry and a file upload before reopening access.
4. If an upgrade fails, keep traffic off. Resolve the failure and rerun
   startup. Never edit previous migrations or erase the migration journal.
   If rollback requires older data, [restore](backup.md#before-an-upgrade) the
   matching volumes, configuration and release together. Rolling back
   containers alone does not undo SQL changes.

The generated credentials are for a new installation. Changing a password
in a file alone cannot rotate an initialized database owner's password.
Preserve the signing and integration keys. A lost encryption key can require
users to reconnect providers. To stop Kamille for good, see
[stop or remove Kamille](backup.md#stop-or-remove-kamille).

### Updating to the `front` network

Earlier versions had one network for all services. The web container is now
only on the [`front` network](#behind-a-tls-proxy). Check two things.

- **A proxy in its own container** no longer reaches `web:80` over the
  project's default network. Connect it to `front` with an address from 3 to
  7, for example in `compose.override.yaml`. Once the proxy replaces
  `X-Forwarded-For`, use that address for `KAMILLE_WEB_TRUSTED_PROXIES`. A
  proxy on the host still reaches `127.0.0.1:8080`.

  ```yaml
  services:
    proxy:
      networks:
        front:
          ipv4_address: 172.16.83.3
  ```

- **`KAMILLE_API_TRUSTED_PROXIES` in `.env.integrations`** still takes
  precedence. A value that names the previous network does not include the
  web container's new address, so all visitors would share one address and
  its limits. Remove the line. Compose then sets the right value.

### Update the database before a deploy

A hosting platform that runs one command before it replaces the API can use
`migrate-deploy` from the new API image. It is for installations whose logins
already exist. Compose keeps using its `migrate` job.

The command applies new migrations, syncs the exercise catalog and reapplies
the grants. It needs only `KAMILLE_MIGRATION_DATABASE_URL` with the schema
owner's login. Give that variable to this step, not to the running API. It
creates no login and sets no password. Any failure gives a nonzero exit status,
and it is safe to run again. With nothing new it leaves the schema, grants and
catalog as they are.

| Optional variable | Default | Purpose |
| --- | --- | --- |
| `KAMILLE_JOBS_ROLE` | `km_jobs` | Existing login of the job workers |
| `KAMILLE_PUSH_ROLE` | `km_push` | Existing login of the push worker |
| `KAMILLE_MIGRATION_LOCK_SECONDS` | `60` | Longest wait for another migration to finish |

Both logins must already be separate. Before any change the command refuses a
login with other memberships, administrative attributes, `CREATE` on the
`public` schema, direct table access, or a function meant only for the other
worker.

The previous API version keeps serving during this step and until the new one
is ready. Everything the step changes must therefore work for both versions.

- Migrations must only add to the schema. Remove or rename a table or column
  only in a later release, once no running version uses it.
- A writer function (`public.kamille_api_*`) cannot yet be removed in a release
  deployed this way. Its arguments and result cannot change, and it cannot be
  dropped and created again. The serving version is ready only while every
  function it was granted exists unchanged, and `writer.sql` fails if the writer
  can run a function outside its list. Add new functions under new names and
  keep the old ones granted. This works only once the serving version accepts
  additional writer functions in its readiness check
  ([#10](https://github.com/kamille-app/kamille/pull/10)). A version without
  that change answers 503 as soon as the new function is granted. Removal needs
  an intermediate release that accepts a retired function without requiring it.
  The project has no such step yet.
- `auth.sql` replaces sign-in functions and a view at once, outside the
  migration history. They must keep working for the previous version. It also
  locks the sign-in view and then the `kamille_auth.erasures` table
  exclusively, until the file is done. Sign-in waits for the view and account
  deletion waits for the table. This step waits up to 5 seconds for each lock,
  but sign-in gives up after 2.5 seconds. If something else keeps the view or
  the table in use, sign-ins and account deletions can fail meanwhile.

Rolling back the API does not undo schema changes. An older image also refuses
a database with newer migrations, so skip this command for a rollback.

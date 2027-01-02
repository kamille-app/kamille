# Hosting Kamille

The [quick start](../README.md#try-it-locally) installs the published images
on one machine. This guide explains the installation and takes it to a public
address. Use a dedicated Compose project and start from an empty database.
The migration command understands this repository's SQLx history only.

## Install from published images

Commits on `main` that pass CI are published for AMD64 and ARM64 at
`ghcr.io/kamille-app/kamille-api` and `ghcr.io/kamille-app/kamille-web`. You
can download them without signing in. A release is the Git commit it was built
from. The two images and `compose.yaml` must come from the same one.

```sh
git clone https://github.com/kamille-app/kamille.git
cd kamille
sh scripts/configure.sh
sh scripts/use-release.sh
docker compose up -d --build
```

[`use-release.sh`](../scripts/use-release.sh) takes the newest release. It
downloads both images, checks that they belong together, checks out their
commit and writes their digests to `.env`.

```dotenv
KAMILLE_API_IMAGE=ghcr.io/kamille-app/kamille-api@sha256:<digest>
KAMILLE_WEB_IMAGE=ghcr.io/kamille-app/kamille-web@sha256:<digest>
```

**This pins the version.** Kamille keeps these images until you
[take another release](#take-another-release).

`--build` in the last command only builds a small helper that sets up the
file storage. If you changed `compose.yaml`, Git may refuse to check out
another release. Put your changes in `compose.override.yaml` instead.

### First visit to a remote server

Kamille listens only on the server itself. To open it before HTTPS is set up,
forward the port from your own computer, and keep the command running.

```sh
ssh -N -L 8080:localhost:8080 you@server.example.org
```

Then open `http://localhost:8080` in your browser.

## What you need

- **Processor:** AMD64 or ARM64.
- **Disk:** about 1 GB for the images of one release, and about 100 MB for an
  empty installation. An upgrade needs up to 300 MB more until you remove the old
  images. Your entries and pictures come on top.
- **Memory:** right after the start, with one account, all containers together
  used about 280 MiB. **How much a busy installation needs is not measured.**
  Pictures and imports need far more for a moment, which is why the API may
  use up to 1 GiB. See [memory limits](#memory-limits).

- **Building from source** instead took about 4 minutes on 4 processors, needed
  about 2.6 GiB of free memory and left 2 GB of build cache. A small server
  should use the published images.

These numbers come from CI on an AMD64 machine with 16 GB of memory.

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

**From outside, only your proxy has to be reachable.** Open port 443 for
HTTPS and port 80 for the redirect and for certificates that are checked over
HTTP. Keep 8080 closed. Compose binds it to the machine itself. The server
needs outgoing HTTPS for the services you enable, and access to
`github.com`, `ghcr.io` and Docker Hub for installations and upgrades.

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

### Running without email

Kamille works with `EMAIL_DELIVERY=off`. Then nobody gets codes, links or
notices, which has these effects.

- **Registration.** People cannot sign up themselves. [Create their account](cli.md#create-an-account)
  on the command line.
- **Forgotten passwords.** People cannot reset them. Use
  [`users reset-password`](cli.md#disable-re-enable-or-reset-a-password).
- **Email address.** People cannot change it.
- **Notices.** Nobody hears about a sign-in from a new device, and there are
  no summary or reminder emails.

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
   `172.16.83.1`. Separate several addresses or CIDR ranges with spaces. If
   Cloudflare sits in front of your proxy, see
   [behind Cloudflare](#behind-cloudflare).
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

### Complete proxy examples

Both examples serve only `kamille.example.org`, which you replace everywhere,
and work with the settings above, including
`KAMILLE_WEB_TRUSTED_PROXIES=172.16.83.1`. CI runs both in front of the
published images, with the largest allowed upload.

**Caddy** gets and renews the certificate itself. This is the whole
`Caddyfile`. Caddy sends every host name from port 80 to HTTPS, and refuses
all others there.

<!-- published-test: caddy -->
```caddyfile
kamille.example.org {
	reverse_proxy 127.0.0.1:8080 {
		header_up X-Forwarded-For {remote_host}
	}
}
```

**nginx** needs a certificate from another program. The paths are those that
Certbot uses. Without `client_max_body_size` nginx refuses uploads above 1 MB.
Access logs are off because addresses can contain one-time codes and signed
links to files.

**This needs nginx 1.19.4 or newer.** `nginx -v` shows yours. Older versions do
not know `ssl_reject_handshake`. The first two blocks refuse every other host
name. nginx allows only one `default_server` for each port, so remove the
default site that came with your nginx, or leave out these blocks if one of
your own sites is the default. The example listens on IPv4. If your host name
also has an IPv6 address, add a line for `[::]:80` or `[::]:443` next to each
`listen` line, with the same words after it.

<!-- published-test: nginx -->
```nginx
server {
    listen 80 default_server;
    access_log off;
    return 444;
}

server {
    listen 443 ssl default_server;
    ssl_reject_handshake on;
    access_log off;
    return 444;
}

server {
    listen 80;
    server_name kamille.example.org;
    access_log off;
    return 301 https://$host$request_uri;
}

server {
    listen 443 ssl;
    server_name kamille.example.org;
    access_log off;

    ssl_certificate /etc/letsencrypt/live/kamille.example.org/fullchain.pem;
    ssl_certificate_key /etc/letsencrypt/live/kamille.example.org/privkey.pem;

    client_max_body_size 11m;

    location / {
        proxy_pass http://127.0.0.1:8080;
        proxy_http_version 1.1;
        proxy_buffering off;
        proxy_set_header Host $host;
        proxy_set_header X-Forwarded-For $remote_addr;
    }
}
```

### Behind Cloudflare

If visitors reach your TLS proxy through Cloudflare, the address that connects
to it is Cloudflare's. All visitors would then share a few addresses and their
limits. Have the proxy take the visitor's address from `CF-Connecting-IP`, but
only if Cloudflare sent the request. It keeps replacing `X-Forwarded-For`, and
`KAMILLE_WEB_TRUSTED_PROXIES` still names only your proxy.

In both examples, replace the two ranges with **all** of
[Cloudflare's](https://www.cloudflare.com/ips/). Check the list from time to
time. Visitors who come through a range that is missing share one address.

**nginx:** put these lines at the top of the file with the example above. nginx
needs its real IP module for this. `nginx -V` then shows
`--with-http_realip_module`.

<!-- published-test: nginx-cloudflare -->
```nginx
set_real_ip_from 192.0.2.0/24;
set_real_ip_from 2001:db8::/32;
real_ip_header CF-Connecting-IP;
```

**Caddy:** put this block at the top of the `Caddyfile`, and change the line in
the example to `header_up X-Forwarded-For {client_ip}`.

<!-- published-test: caddy-cloudflare -->
```caddyfile
{
	servers {
		trusted_proxies static 192.0.2.0/24 2001:db8::/32
		client_ip_headers CF-Connecting-IP
	}
}
```

CI runs both, with a local address in place of Cloudflare. It checks that the
API counts two visitors separately, and that somebody who goes around
Cloudflare cannot choose an address.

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
3. [Take the new release](#take-another-release). If you build from source,
   check out the commit and build both images instead. Run
   `docker compose up -d --build`. Check the one-shot jobs, readiness, sign-in,
   a saved entry and a file upload before reopening access.
4. If an upgrade fails, keep traffic off. Resolve the failure and rerun
   startup. Never edit previous migrations or erase the migration journal.
   To go back, [restore the backup](backup.md#before-an-upgrade) from before
   the upgrade. It brings back the volumes, configuration and release
   together, and names the old images, so there is nothing to build. Changing
   only the images back does not undo SQL changes, and an older release
   refuses a database with newer migrations.

The generated credentials are for a new installation. Changing a password
in a file alone cannot rotate an initialized database owner's password.
Preserve the signing and integration keys. A lost encryption key can require
users to reconnect providers. To stop Kamille for good, see
[stop or remove Kamille](backup.md#stop-or-remove-kamille).

### Take another release

Run this in the installation folder. It works for every installation made with
`git clone`, whatever its version and also if you built the images yourself
until now.

<!-- published-test: release -->
```sh
git fetch --quiet origin main &&
  git show FETCH_HEAD:scripts/use-release.sh > .git/use-release.sh &&
  sh .git/use-release.sh
```

This takes the newest release. For a certain one, add its full commit to the
last line. Not every commit on `main` has images. The script stops if one is
missing, and then changes nothing.

To read the script first, run only the first two lines and open
`.git/use-release.sh`. Each time, these lines get the newest version of the script. They keep
it inside `.git`, because the script checks out the source of the release, and
an older release does not contain the script.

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

### Updating to jobs that always run

Background jobs had eight settings of their own. Now an API that can save
always runs all of them. With the `compose.yaml` of this repository there is
nothing to do. For another set-up:

- **These settings have no effect any more:** `KAMILLE_STANDALONE`,
  `KAMILLE_RUST_JOBS`, `KAMILLE_RUST_BOOK_IMPORTS`, `KAMILLE_RUST_LETTERBOXD`,
  `KAMILLE_RUST_TODOIST`, `KAMILLE_RUST_HARDCOVER`, `KAMILLE_RUST_HEVY_EXPORT`
  and `KAMILLE_RUST_GITHUB_SYNC`. The new version starts with them and without
  them. The log names those that are set.
- **Remove them only when you no longer want to go back.** An older version
  needs all eight with the value `1`, see [below](#going-back-from-it).
- **An API that ran without jobs** now needs the settings of the jobs too: both
  database logins, Redis, the file storage, `INTEGRATIONS_KMS_KEY` and
  `EMAIL_DELIVERY`. It stops with a message that names what is missing.
- **An API without `KAMILLE_API_WRITE_DATABASE_URL`** stops. Set
  `KAMILLE_API_WRITER_PAUSED=1` if it is meant to
  [save nothing](configuration.md#a-server-that-saves-nothing).
- **If `KAMILLE_STANDALONE` was not `1`,** clear
  [the old queue](rust-jobs.md#the-old-queue) first.
- **`KAMILLE_RUST_PUSH` and `KAMILLE_RUST_PICTURES` are still a choice.** A
  missing one now means off. Keep both set, also to `0`: an older version stops
  without them.

An API that refuses to start does so before it runs a job or answers a
request. A host that waits for `/readyz` keeps the old version running then.

#### Going back from it

With Compose, an older version comes with its own `compose.yaml`, which has all
of these settings. For another set-up, change the settings before the version:

1. Set all eight to `1` again. The new version ignores them, so it can keep
   running.
2. Check that `KAMILLE_RUST_PUSH` and `KAMILLE_RUST_PICTURES` are set to `0` or
   `1`.
3. Start the older version.

In the other order, the older version does not work until you have done both.
Without any of the eight it starts, but runs no job and never becomes ready.
With only some of them, or without one of the other two, it stops. The jobs stay
in the same queue, so nothing has to move.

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

- Migrations must only add to the schema, except for what the serving version
  no longer requires. It is ready only while every table, view, column and
  function that it requires exists, also one that it never uses.
- So something goes in two releases. The first one stops requiring it and names
  it in [retired.json](../api/retired.json). The second one drops it. **Deploy
  the first one before you apply the second one's migrations**, and do not skip
  it. The release notes of the second one name the first.
- If you skip it, the version that still serves answers 503 on `/readyz` as soon
  as the migration is done, until the new one is ready. It cannot start again
  either, so there is no way back without a [backup](backup.md).
- The arguments and the result of a writer function (`public.kamille_api_*`)
  cannot change, and it cannot be dropped and created again. Add a new one under
  a new name and keep the old one granted. A version older than
  [#10](https://github.com/kamille-app/kamille/pull/10) answers 503 as soon as
  the new function is granted.
- `auth.sql` replaces sign-in functions and a view at once, outside the
  migration history. They must keep working for the previous version. It also
  locks the sign-in view and then the `kamille_auth.erasures` table
  exclusively, until the file is done. Sign-in waits for the view and account
  deletion waits for the table. This step waits up to 5 seconds for each lock,
  but sign-in gives up after 2.5 seconds. If something else keeps the view or
  the table in use, sign-ins and account deletions can fail meanwhile.

Rolling back the API does not undo schema changes. An older image also refuses
a database with newer migrations, so skip this command for a rollback.

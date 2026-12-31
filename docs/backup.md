# Back up, restore and remove Kamille

These steps are for the Compose installation from the
[quick start](../README.md#try-it-locally). Run the commands from the
installation folder, the one with `compose.yaml` and `.env`. CI runs the
backup, restore and removal commands on a test installation. It checks that an
account, a setting, a queue entry and an uploaded file come back.

## What to back up

| What | Where | Without it |
| --- | --- | --- |
| Database | `pgdata` volume | Accounts and all entries are lost |
| Uploaded files | `objects` volume | Photos and other uploads are lost |
| Queues | `queues` volume | Waiting imports, retries and syncs are lost |
| Secrets and settings | `.env`, and `.env.integrations` and `compose.override.yaml` if you made them | The database passwords no longer match, and connected accounts cannot be read |
| Version | Git commit of the installation folder | You have to guess which version fits the data |

The three volumes and `.env` belong together. Always back up and restore them
as one set. The `chunks` volume holds only older website files for open
browser tabs, and Kamille fills it again.

## Back up

Kamille is offline while the backup runs. Stopping it first means that the
database, files and queues all show the same moment.

Choose a new folder name for each backup and change the `backup=` line. The
block stops if the folder exists or if a step fails.

<!-- compose-test: back-up -->
```sh
(
  set -eu
  umask 077
  backup=../kamille-backup-1
  mkdir "$backup"
  docker compose down
  git rev-parse HEAD > "$backup/revision"
  for file in .env .env.integrations compose.override.yaml; do
    if [ -e "$file" ]; then cp "$file" "$backup/"; fi
  done
  docker compose run --rm -T --no-deps --entrypoint tar db \
    -C /var/lib/postgresql/data -czf - . > "$backup/pgdata.tar.gz"
  docker compose run --rm -T --no-deps --entrypoint tar storage-volume \
    -C /data -czf - . > "$backup/objects.tar.gz"
  docker compose run --rm -T --no-deps --entrypoint tar redis \
    -C /data -czf - . > "$backup/queues.tar.gz"
  for part in pgdata objects queues; do
    tar -tzf "$backup/$part.tar.gz" > /dev/null
  done
  echo "Backup complete"
)
```

Wait for `Backup complete`, then start Kamille again.

```sh
docker compose up -d
```

The backup contains every password, key and personal entry. Encrypt it, keep
a copy on another machine and limit who can read it. Files that start with a
dot are part of it, so copy the whole folder.

## Before an upgrade

Make a backup before every upgrade, while the old version is still checked
out. New versions can change the database, and going back to older containers
does not undo that. If an upgrade fails and you want the old version back:

1. Check that the backup is complete and copied elsewhere.
2. Run `docker compose down -v`. This **deletes the current data**.
3. Move `.env`, `.env.integrations` and `compose.override.yaml` out of the
   folder.
4. Restore the backup as described below. Stay in the same folder and run
   only the `git checkout` line of step 1.

## Restore

Restore into an installation without data. The database files need PostgreSQL
16 and the same processor type (AMD64 or ARM64) as the original machine.

1. Get the source at the version of the backup. Start in the folder that
   contains `kamille-backup-1`. Do not run `scripts/configure.sh`, because
   `.env` comes from the backup.

   Compose names the volumes after the installation folder. Use a new folder
   name, so that this installation cannot touch the volumes of another one.
   Keep the name afterwards. If `.env` sets `COMPOSE_PROJECT_NAME`, that name
   counts instead.

   ```sh
   git clone https://github.com/kamille-app/kamille.git kamille-restored
   cd kamille-restored
   git checkout "$(cat ../kamille-backup-1/revision)"
   ```

2. Put the settings and data back. The block stops if there is already an
   `.env` or a database.

   <!-- compose-test: restore -->
   ```sh
   (
     set -eu
     umask 077
     backup=../kamille-backup-1
     for part in pgdata objects queues; do
       tar -tzf "$backup/$part.tar.gz" > /dev/null
     done
     if [ -e .env ]; then echo "Move .env away first" >&2; exit 1; fi
     for file in .env .env.integrations compose.override.yaml; do
       if [ -e "$backup/$file" ]; then cp "$backup/$file" .; fi
     done
     docker compose run --rm -T --no-deps --entrypoint sh db -ec '
       cd /var/lib/postgresql/data
       if [ -n "$(ls -A)" ]; then echo "The database is not empty" >&2; exit 1; fi
       tar -xzpf -' < "$backup/pgdata.tar.gz"
     docker compose run --rm -T --no-deps --entrypoint tar storage-volume \
       -C /data -xzpf - < "$backup/objects.tar.gz"
     docker compose run --rm -T --no-deps --user 0:0 --entrypoint tar redis \
       -C /data -xzpf - < "$backup/queues.tar.gz"
     echo "Restore complete"
   )
   ```

   If it reports a database that is not empty, find out whose data it is
   before you delete anything. If it stops later, the volumes hold part of
   the backup. Run `docker compose down -v` in the new folder, move `.env` away
   and repeat this step.

3. Build the two application images. Skip this if `.env` names
   [published images](releasing.md#run-a-published-revision).

   ```sh
   docker compose -f compose.build.yaml build api web
   ```

4. Start Kamille and wait until it is ready.

   ```sh
   docker compose up -d --build
   curl --fail --retry 15 --retry-all-errors --retry-delay 1 http://localhost:8080/readyz
   ```

5. Sign in with an existing account. Check a recent entry and an uploaded
   photo.

### Try a restore

Test your backup before you need it, on another machine. A restored copy
continues the background jobs. It can send email and sync connected accounts
while the original does the same, so keep it off the internet.

1. Follow steps 1 to 3 above.
2. In the restored `.env`, set `KAMILLE_PUBLIC_ORIGIN=http://localhost:8080`
   and `KAMILLE_LOCAL_HTTP=1`, so that you can sign in without your proxy.
   Remove `KAMILLE_API_TRUSTED_PROXIES` from `.env.integrations` if it is there.
3. Run `docker compose up -d --build storage-init`. It fetches what is still
   missing and does not start the API.
4. Disconnect the machine from the internet and run `docker compose up -d`.
5. Sign in at `http://localhost:8080` and check an entry and a photo.

## Stop or remove Kamille

`docker compose down` stops Kamille and keeps all data. `docker compose up -d`
starts it again.

To remove Kamille, first make a backup if you may want the data later. The
next command **deletes all accounts, entries and files** of this installation,
with its containers, networks and images. It cannot be undone.

<!-- compose-test: remove -->
```sh
docker compose down -v --rmi all
```

Docker keeps an image that another container still uses. These things remain
until you remove them yourself:

- The installation folder with `.env` and `.env.integrations`, and your
  backups.
- Docker's build cache, which other projects may share.
- Your proxy settings and DNS entry.
- Apps, keys and webhooks you registered with other services. Revoke them
  there.

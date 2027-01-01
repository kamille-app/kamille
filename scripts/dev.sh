#!/usr/bin/env bash
# Run the API and the web app on this machine against a throwaway database.
# See docs/development.md.
set -euo pipefail
umask 077
# With an exported CDPATH, `cd` can land in another folder.
unset CDPATH
script=${BASH_SOURCE[0]}
[[ $script == /* ]] || script=$PWD/$script
cd -P -- "${script%/*}/.." >/dev/null
root=$PWD

usage() {
  cat <<'TEXT'
usage: bash scripts/dev.sh [--reset] [--online] [--check]
       bash scripts/dev.sh --self-test

  --reset   delete the data of earlier runs first
  --online  let the API reach public services, for example for food searches
  --check   stop again as soon as everything runs, exit 0 if it did
  --self-test  test how the script recognizes its processes and its folder
TEXT
}
fail() { echo "$1" >&2; exit 1; }

reset='' online='' check='' self_test=''
for arg in "$@"; do
  case $arg in
    --reset) reset=1 ;;
    --online) online=1 ;;
    --check) check=1 ;;
    --self-test) self_test=1 ;;
    -h | --help) usage; exit 0 ;;
    *) usage >&2; exit 2 ;;
  esac
done

[[ $root/scripts/dev.sh -ef $script ]] || fail "Run scripts/dev.sh from its place in the repository."
state=$root/.dev
marker='Made by scripts/dev.sh. Safe to delete while the script is not running.'

# Delete the named entries of .dev/, and only there.
is_ours() {
  [[ $1 == /* && $1 == "$root/.dev" && -d $1 && ! -L $1 && -f $1/README && $(<"$1/README") == "$marker" ]]
}
wipe() {
  local name
  is_ours "$state" || fail "$state was not made by this script. Nothing was deleted."
  for name in "$@"; do rm -rf -- "$state/${name:?}"; done
}

# When a process started, from a source that a corrected clock does not change.
# With it, a number that another process got later is not mistaken for ours.
# Linux: `ps` works this out from the current time, so it can move. The kernel's
# clock ticks since boot cannot, and the boot ID tells one boot from the next.
# macOS: the kernel stores the date once, when the process starts, and `ps`
# prints that. A fixed time zone and language keep the text the same.
ticks() {
  # The name in parentheses can itself hold spaces and parentheses. After the
  # last one come the state, which is field 3, and the start, field 22.
  local fields
  read -r -a fields <<<"${1##*)}"
  [[ ${fields[0]:-Z} == Z ]] || echo "${fields[19]:-}"
}
started() {
  local line start
  if [[ $(uname) == Linux ]]; then
    line=$(cat "/proc/$1/stat" 2>/dev/null) || return 0
    start=$(ticks "$line")
    [[ -z $start ]] || echo "$start $(</proc/sys/kernel/random/boot_id)"
  else
    LC_ALL=C TZ=UTC ps -o lstart= -p "$1" 2>/dev/null || true
  fi
}

if [[ -n $self_test ]]; then
  expect() { [[ $2 == "$3" ]] || fail "$1: expected '$2', got '$3'"; }
  rest='1 1 0 -1 4194560 100 0 0 0 5 6 0 0 20 0 1 0 987654 1000 50 18446744073709551615'
  expect 'plain name' 987654 "$(ticks "42 (redis-server) S 1 $rest")"
  expect 'name with parentheses' 987654 "$(ticks "42 (a) S 1 (b) 7 c)) R 1 $rest")"
  expect 'name with a line break' 987654 "$(ticks "42 (a
b) S 1 $rest")"
  expect 'ended process' '' "$(ticks "42 (bun) Z 1 $rest")"

  folder=$(mktemp -d "${TMPDIR:-/tmp}/dev-self-test.XXXXXXXX")
  trap 'kill "${first:-}" "${second:-}" 2>/dev/null || true; rm -rf -- "$folder"' EXIT
  # A real process with such a name. A script keeps the name of its file on Linux.
  odd="$folder/a) S 1 (b"
  printf '#!/bin/sh\nsleep 30 & trap "kill $!" TERM; wait\n' >"$odd"
  chmod 700 "$odd"
  "$odd" & first=$!
  sleep .2
  before=$(started "$first")
  sleep 1.2
  "$odd" & second=$!
  sleep .2
  [[ -n $before ]] || fail 'No start for a running process'
  expect 'second read of a running process' "$before" "$(started "$first")"
  [[ $(started "$second") != "$before" ]] || fail 'Two processes look the same'
  kill "$first"
  wait "$first" 2>/dev/null || true
  expect 'process that has ended' '' "$(started "$first")"

  root=$folder
  mkdir "$root/.dev" "$root/other"
  ! is_ours "$root/.dev" || fail 'Accepted a folder without the marker'
  echo "$marker" | tee "$root/.dev/README" >"$root/other/README"
  is_ours "$root/.dev" || fail 'Refused its own folder'
  for path in '' / .dev "$root" "$root/" "$root/other" "$root/.dev/" "$root/other/../.dev"; do
    ! is_ours "$path" || fail "Accepted '$path'"
  done
  mv "$root/.dev" "$root/moved"
  ln -s moved "$root/.dev"
  ! is_ours "$root/.dev" || fail 'Accepted a link'
  echo 'Recognizes its processes and its folder'
  exit 0
fi

# The API accepts sign-ins only from this browser address, so it is fixed.
web_port=58081
address=http://127.0.0.1:$web_port

# -- What has to be there ----------------------------------------------------

[[ $EUID != 0 ]] || fail "PostgreSQL does not run as root. Use a normal account."
for tool in cargo bun redis-server; do
  command -v "$tool" >/dev/null || fail "$tool was not found. See docs/development.md."
done
postgres=''
if [[ -n ${PG_BIN:-} ]]; then
  folders=("$PG_BIN")
else
  found=$(command -v initdb || true)
  folders=(/opt/homebrew/opt/postgresql@16/bin /usr/local/opt/postgresql@16/bin
    /usr/lib/postgresql/16/bin /usr/pgsql-16/bin "${found%/*}")
fi
for folder in "${folders[@]}"; do
  if [[ -x $folder/initdb && $("$folder/initdb" --version) == *" 16."* ]]; then
    postgres=$folder
    break
  fi
done
[[ -n $postgres ]] ||
  fail "PostgreSQL 16 was not found. Install it or set PG_BIN to the folder with initdb."
# Vite would hand these to the web app. The main .env is never read.
for file in web/.env web/.env.local web/.env.development web/.env.development.local; do
  [[ ! -e $file ]] || fail "Move $file away first. This script takes no settings from .env files."
done

script() { bun --no-env-file -e "$@"; }
free_port() {
  script 'const s = Bun.listen({hostname: "127.0.0.1", port: 0, socket: {data() {}}}); console.log(s.port); s.stop()'
}
port_is_free() {
  script 'try { Bun.listen({hostname: "127.0.0.1", port: Number(process.argv[1]), socket: {data() {}}}).stop() } catch { process.exit(1) }' "$1"
}
answers() {
  script 'const r = await fetch(process.argv[1], {redirect: "manual"}).catch(() => null); process.exit(r?.status === 200 ? 0 : 1)' "$1"
}

# -- One run at a time, and an end to everything it started -------------------

# Each file in run/ names a process of this script and when it started.
record() { echo "$2 $(started "$2")" >"$state/run/$1"; }
running() {
  local pid since now
  [[ -f $state/run/$1 ]] && read -r pid since <"$state/run/$1" || return 1
  # `read` drops outer spaces, so read both times.
  read -r now <<<"$(started "$pid")"
  [[ -n $since && $since == "$now" ]] && echo "$pid"
}
finish() {
  local pid
  if pid=$(running "$1"); then
    kill "$pid" 2>/dev/null || true
    for _ in {1..150}; do
      running "$1" >/dev/null || break
      sleep .1
    done
    if running "$1" >/dev/null; then kill -9 "$pid" 2>/dev/null || true; fi
  fi
  rm -f "$state/run/$1"
}
finish_all() {
  finish web
  finish api
  finish redis
  if running postgres >/dev/null; then
    "$postgres/pg_ctl" -D "$state/postgres" -m fast -w stop >/dev/null || true
  fi
  rm -f "$state/run/postgres"
}
own() { (set -C; echo "$$ $(started $$)" >"$state/run/owner") 2>/dev/null; }
cleanup() {
  local pid
  trap '' INT TERM HUP
  finish_all
  # Whatever this shell started itself is certainly ours.
  for pid in $(jobs -pr); do kill "$pid" 2>/dev/null || true; done
  rm -f "$state/run/owner"
}

mkdir -p "$state"
if [[ -z $(ls -A "$state") ]]; then echo "$marker" >"$state/README"; fi
is_ours "$state" || fail "$state was not made by this script. Move it away first."
# Passwords are in here, so nobody else may look inside.
chmod 700 "$state"
mkdir -p "$state/run" "$state/logs"
if ! own; then
  if pid=$(running owner); then
    fail "scripts/dev.sh already runs in this checkout (process $pid). Open $address or stop it first."
  fi
  # An earlier run was killed. End what it left behind.
  finish_all
  rm -f "$state/run/owner"
  own || fail "Another scripts/dev.sh is starting in this checkout."
fi
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM HUP

port_is_free "$web_port" ||
  fail "Port $web_port is in use, maybe by this script in another checkout. Stop that first."
if [[ -n $reset ]]; then
  wipe ready settings psql.env cli.env postgres redis release logs
  mkdir "$state/logs"
fi

# -- Build --------------------------------------------------------------------

echo "Installing the web dependencies"
(cd web && bun install --frozen-lockfile) >"$state/logs/install.log" 2>&1 ||
  { cat "$state/logs/install.log" >&2; exit 1; }
echo "Building the API. The first build takes several minutes"
cargo build --locked --manifest-path api/Cargo.toml -p kamille-api \
  --bin kamille-api --bin kamille-migrate --message-format=json-render-diagnostics >"$state/logs/build.jsonl"
built() {
  script 'const rows = (await Bun.file(process.argv[1]).text()).trim().split("\n").map((line) => JSON.parse(line));
    console.log(rows.find((r) => r.executable && r.target.name === process.argv[2]).executable)' "$state/logs/build.jsonl" "$1"
}
api=$(built kamille-api)
migrate=$(built kamille-migrate)

# From here on, pass nothing from the caller's shell to what gets started.
for name in $(compgen -e); do
  case $name in
    PATH | HOME | USER | LOGNAME | TMPDIR | TERM) ;;
    *) export -n "$name" ;;
  esac
done
export LC_ALL=C TZ=UTC NO_COLOR=1

# -- Database and Redis ---------------------------------------------------------

# A first run that was interrupted leaves no `ready` file. Start over then.
if [[ ! -f $state/ready ]]; then
  echo "Creating a new database in .dev/"
  wipe settings postgres redis
  script 'const hex = () => Buffer.from(crypto.getRandomValues(new Uint8Array(24))).toString("hex");
    for (const name of ["owner", "reader", "writer", "auth", "jobs", "push", "redis"]) console.log(`${name}_password=${hex()}`);
    console.log(`signing_secret=${hex()}`);
    console.log(`encryption_key=${Buffer.from(crypto.getRandomValues(new Uint8Array(32))).toString("base64")}`)' >"$state/settings"
fi
. "$state/settings"
if [[ ! -f $state/ready ]]; then
  "$postgres/initdb" -D "$state/postgres" -U postgres --pwfile=<(echo "$owner_password") \
    -A scram-sha-256 -E UTF8 --no-locale >"$state/logs/initdb.log" 2>&1 ||
    { cat "$state/logs/initdb.log" >&2; exit 1; }
fi
database_port=$(free_port)
"$postgres/pg_ctl" -D "$state/postgres" -l "$state/logs/postgres.log" -w \
  -o "-h 127.0.0.1 -p $database_port -c unix_socket_directories=''" start >/dev/null ||
  { tail -n 20 "$state/logs/postgres.log" >&2; exit 1; }
record postgres "$(head -n 1 "$state/postgres/postmaster.pid")"
# For a look at the data: (. .dev/psql.env && psql)
cat >"$state/psql.env" <<SETTINGS
export PATH='$postgres':"\$PATH"
export PGHOST=127.0.0.1 PGPORT=$database_port PGUSER=postgres PGDATABASE=postgres PGPASSWORD=$owner_password
SETTINGS
# For the account tool, such as `demo-seed`. See docs/development.md.
cat >"$state/cli.env" <<SETTINGS
export KAMILLE_MIGRATION_DATABASE_URL=postgresql://postgres:$owner_password@127.0.0.1:$database_port/postgres
export BETTER_AUTH_SECRET=$signing_secret INTEGRATIONS_KMS_KEY=$encryption_key EMAIL_DELIVERY=off
SETTINGS
owner() { (. "$state/psql.env" && psql -Xqw -v ON_ERROR_STOP=1 "$@"); }
if [[ ! -f $state/ready ]]; then
  (
    export reader_password writer_password auth_password jobs_password push_password
    owner <<'SQL'
\getenv reader reader_password
\getenv writer writer_password
\getenv auth auth_password
\getenv jobs jobs_password
\getenv push push_password
-- Keep the passwords out of the server log and of error messages.
\set VERBOSITY terse
SET log_statement = none;
SET log_min_error_statement = panic;
SET log_min_duration_statement = -1;
CREATE ROLE km_reader LOGIN PASSWORD :'reader';
ALTER ROLE km_reader SET default_transaction_read_only = on;
CREATE ROLE km_writer LOGIN PASSWORD :'writer';
CREATE ROLE km_auth LOGIN PASSWORD :'auth';
CREATE ROLE km_jobs LOGIN PASSWORD :'jobs';
CREATE ROLE km_push LOGIN PASSWORD :'push';
SQL
  )
  touch "$state/ready"
fi

# Lay out the files as in the API image. Every start applies new migrations.
echo "Applying the migrations, the exercise catalogue and the grants"
release=$state/release
catalogue=web/src/lib/fitness/catalog
wipe release
mkdir -p "$release/api/grants" "$release/$catalogue"
cp -R api/migrations "$release/api/"
cp api/grants/{auth,jobs}.sql "$release/api/grants/"
bun --no-env-file api/grants.ts >"$release/api/grants/reader.sql"
bun --no-env-file api/writer-grants.ts >"$release/api/grants/writer.sql"
cp "$catalogue/exercises.json" "$release/$catalogue/"
(
  cd "$release"
  export KAMILLE_MIGRATION_DATABASE_URL=postgresql://postgres:$owner_password@127.0.0.1:$database_port/postgres
  "$migrate" deploy
) || fail "The database was not updated. If you changed a migration that was already applied, use --reset."
owner -c 'GRANT kamille_api_reader TO km_reader' -c 'GRANT kamille_api_writer TO km_writer' \
  -c 'GRANT kamille_auth_service TO km_auth' 2>/dev/null

wait_for() {
  local name=$1
  shift
  for _ in {1..240}; do
    if "$@"; then return; fi
    running "$name" >/dev/null || break
    sleep .25
  done
  tail -n 20 "$state/logs/$name.log" >&2
  fail "$name did not start."
}
mkdir -p "$state/redis"
redis_port=$(free_port)
cat >"$state/redis/redis.conf" <<SETTINGS
bind 127.0.0.1
port $redis_port
requirepass $redis_password
dir "$state/redis"
appendonly yes
save ""
SETTINGS
redis-server "$state/redis/redis.conf" >"$state/logs/redis.log" 2>&1 </dev/null &
record redis $!
wait_for redis grep -q 'Ready to accept connections' "$state/logs/redis.log"

# -- The API and the web app ------------------------------------------------------

echo "Starting the API and the web app"
api_port=$(free_port)
(
  login() { echo "postgresql://km_$1:$2@127.0.0.1:$database_port/postgres"; }
  export PORT=$api_port KAMILLE_API_BIND=127.0.0.1 KAMILLE_LOCAL_HTTP=1
  DATABASE_URL=$(login reader "$reader_password")
  KAMILLE_API_WRITE_DATABASE_URL=$(login writer "$writer_password")
  KAMILLE_AUTH_DATABASE_URL=$(login auth "$auth_password")
  KAMILLE_JOBS_DATABASE_URL=$(login jobs "$jobs_password")
  KAMILLE_PUSH_DATABASE_URL=$(login push "$push_password")
  export DATABASE_URL KAMILLE_API_WRITE_DATABASE_URL KAMILLE_AUTH_DATABASE_URL
  export KAMILLE_JOBS_DATABASE_URL KAMILLE_PUSH_DATABASE_URL
  export REDIS_URL=redis://:$redis_password@127.0.0.1:$redis_port
  export BETTER_AUTH_SECRET=$signing_secret INTEGRATIONS_KMS_KEY=$encryption_key
  export EMAIL_DELIVERY=off KAMILLE_RUST_PUSH=0 KAMILLE_RUST_PICTURES=0
  export KAMILLE_STANDALONE=1 KAMILLE_RUST_JOBS=1 KAMILLE_RUST_BOOK_IMPORTS=1 KAMILLE_RUST_LETTERBOXD=1
  export KAMILLE_RUST_TODOIST=1 KAMILLE_RUST_HARDCOVER=1 KAMILLE_RUST_HEVY_EXPORT=1 KAMILLE_RUST_GITHUB_SYNC=1
  # The workers need a file storage. Nothing listens here, so uploads fail.
  export S3_ENDPOINT=http://127.0.0.1:1 S3_REGION=local S3_BUCKET=local S3_ACCESS_KEY_ID=none S3_SECRET_ACCESS_KEY=none
  # No proxy listens here, so requests to other machines fail at once.
  if [[ -z $online ]]; then
    export HTTP_PROXY=http://127.0.0.1:1 HTTPS_PROXY=http://127.0.0.1:1 NO_PROXY=127.0.0.1,localhost
  fi
  exec "$api"
) >"$state/logs/api.log" 2>&1 </dev/null &
record api $!
wait_for api answers "http://127.0.0.1:$api_port/readyz"
(
  cd web
  export KAMILLE_DEV_API=http://127.0.0.1:$api_port
  exec bun --no-env-file node_modules/.bin/vite dev
) >"$state/logs/web.log" 2>&1 </dev/null &
record web $!
wait_for web answers "$address/readyz"
wait_for web answers "$address/"

if [[ -n $check ]]; then
  sleep 1
  for name in owner postgres redis api web; do
    running "$name" >/dev/null || fail "$name is not recognized on a second look."
  done
  echo "The API and the web app answer at $address"
  exit 0
fi
cat <<TEXT

Kamille runs at $address

To create the first account, sign up with any address at example.com, such as
alex@example.com. No mail is sent. The API writes the code to its log:

  grep -o '[0-9]* is your Kamille code' .dev/logs/api.log | tail -n 1

Database:  (. .dev/psql.env && psql)
Logs:      .dev/logs/
Web changes appear at once. After changing Rust or SQL, stop and start again.
Ctrl+C stops everything and keeps the data. --reset starts with an empty database.
TEXT
while true; do
  for name in postgres redis api web; do
    if ! running "$name" >/dev/null; then
      tail -n 20 "$state/logs/$name.log" >&2
      fail "$name has stopped. See .dev/logs/$name.log."
    fi
  done
  sleep 1
done

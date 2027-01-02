#!/usr/bin/env bash
# Disposable cluster only. Ignore existing DATABASE_URL, PG* and REDIS_URL.
# Usage: scripts/queue-maintenance.sh [1 | 2 | NAME]
# With a number only that part, so that CI can run both at the same time. Together they are
# everything. With a name only the jobs_of that name below.
set -euo pipefail
part=${1:-} only=
[[ $part =~ ^[12]?$ ]] || only=$part part=
if [[ $# -gt 1 || ( -n $only && -z $(grep -E "(^| )jobs_of $only " "$0") ) ]]; then
  echo "Usage: $0 [1 | 2 | NAME], with NAME from a line with jobs_of" >&2
  exit 2
fi
# These jobs wait the longest. The first part has the others and the rest of this script, which
# compiles more. What is not named here is in the first part.
second=' spotify books watching watching_loop watching_without_key whoop calendar hevy strava_sync productivity reading_imports reading_imports_without_key film_imports film_imports_without_key '
cd "$(dirname "$0")/.."
source scripts/wait-ready.sh
source scripts/ports.sh
source scripts/at-exit.sh
source scripts/beside.sh
umask 077
if [[ -d /opt/homebrew/opt/postgresql@16/bin ]]; then
  export PATH="/opt/homebrew/opt/postgresql@16/bin:$PATH"
elif [[ -d /usr/lib/postgresql/16/bin ]]; then
  export PATH="/usr/lib/postgresql/16/bin:$PATH"
fi
# What Cargo may know of this environment when a test gets a fresh one. Without the names that
# select a profile, CI too, Cargo builds the workspace once more.
cargo_env=()
for name in PATH HOME CARGO_HOME RUSTUP_HOME CI CARGO_TARGET_DIR CARGO_INCREMENTAL CARGO_PROFILE_DEV_DEBUG CARGO_PROFILE_TEST_DEBUG; do
  [[ -z ${!name+set} ]] || cargo_env+=("$name=${!name}")
done
unset PGHOSTADDR PGSERVICE PGOPTIONS DATABASE_URL REDIS_URL KAMILLE_MIGRATION_DATABASE_URL
dir=$(mktemp -d /tmp/km-queue.XXXXXXXX)
cleanup() {
  beside_stop
  if [[ -f "$dir/db/postmaster.pid" ]]; then
    pg_ctl -D "$dir/db" -m fast -w stop || return 1
  fi
  rm -rf -- "$dir"
}
at_exit cleanup
export PGHOST="$dir" PGUSER=postgres PGDATABASE=postgres
bun --no-env-file -e 'console.log(crypto.randomUUID())' > "$dir/password"
initdb -D "$dir/db" -U postgres --pwfile="$dir/password" --auth-local=trust --auth-host=scram-sha-256 -E UTF8 --no-locale >/dev/null
start_postgres "$dir/db" "$dir/log" "-k $dir" env
export PGPORT=$postgres_port
migration_url="postgres://postgres:$(cat "$dir/password")@127.0.0.1:$PGPORT/postgres"
cargo build --locked --manifest-path api/Cargo.toml -p kamille-api --bin kamille-migrate
migrator="$PWD/api/target/debug/kamille-migrate"
migrate() {
  KAMILLE_MIGRATION_DATABASE_URL="$migration_url" "$migrator"
}
migrate > "$dir/migrations" || { tail -5 "$dir/migrations"; exit 1; }
releases=(api/migrations/*.sql)
[[ $(psql -XAtc 'SELECT count(*) FROM public._sqlx_migrations WHERE success') == "${#releases[@]}" ]]
[[ $(psql -XAtc 'SELECT count(*) FROM public._sqlx_migrations WHERE success AND version=1') == 1 ]]
migration_history() {
  psql -XAtc 'SELECT version,checksum,installed_on FROM public._sqlx_migrations ORDER BY version'
}
migration_history > "$dir/history"
migrate > "$dir/again"
migration_history > "$dir/repeated"
cmp "$dir/history" "$dir/repeated"

# Test a failed release on an isolated copy. Leave the queue fixtures on
# the unmodified schema. The two processes must serialize on the same lock.
createdb -T postgres km_recovery
(
  migration_url="${migration_url%/*}/km_recovery"
  export PGDATABASE=km_recovery
  # Only the disposable copy may receive synthetic migrations.
  catalog=web/src/lib/fitness/catalog
  mkdir -p "$dir/release/api/migrations" "$dir/release/$catalog"
  cp "${releases[@]}" "$dir/release/api/migrations/"
  cp "$catalog/exercises.json" "$dir/release/$catalog/"
  cd "$dir/release"
  version=$(psql -XAtc 'SELECT max(version)+1 FROM public._sqlx_migrations')
  tag=$(printf '%04d_recovery' "$version")
  printf '%s\n' 'CREATE TABLE public.release_probe(id integer);' 'SELECT 1/0;' > "api/migrations/$tag.sql"
  if migrate > "$dir/failing" 2>&1; then echo "Unexpected successful migration"; exit 1; fi
  grep -q "Failed $version SQLSTATE 22012" "$dir/failing"
  [[ $(psql -XAtc "SELECT to_regclass('public.release_probe') IS NULL") == t ]]
  migration_history > "$dir/rolled-back"
  cmp "$dir/history" "$dir/rolled-back"
  printf '%s\n' 'CREATE TABLE public.release_probe(id integer);' 'INSERT INTO public.release_probe VALUES(1);' > "api/migrations/$tag.sql"
  migrate > "$dir/one" &
  first=$!
  migrate > "$dir/two" &
  second=$!
  wait "$first"
  wait "$second"
  [[ $(psql -XAtc "SELECT count(*) FROM public._sqlx_migrations WHERE version=$version AND success") == 1 ]]
  [[ $(psql -XAtc 'SELECT count(*) FROM public.release_probe') == 1 ]]
  echo '-- changed' >> "api/migrations/$tag.sql"
  if migrate > "$dir/edited" 2>&1; then echo "Accepted changed history"; exit 1; fi
  grep -q "Edited SQLx migration $version" "$dir/edited"
  rm "api/migrations/$tag.sql"
  if migrate > "$dir/missing" 2>&1; then echo "Accepted missing history"; exit 1; fi
  grep -q "Missing SQLx migration $version" "$dir/missing"
  echo "Verified release rollback, retry and concurrent migration lock"
)
worker_password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
push_password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
psql -X -v ON_ERROR_STOP=1 <<SQL
CREATE EXTENSION IF NOT EXISTS pg_stat_statements WITH SCHEMA public;
CREATE ROLE km_test_worker LOGIN PASSWORD '$worker_password';
CREATE ROLE km_test_push LOGIN PASSWORD '$push_password';
SQL
psql -X -v jobs_role=km_test_worker -v push_role=km_test_push -f api/grants/jobs.sql
bun --no-env-file api/writer-grants.ts | psql -X -v ON_ERROR_STOP=1
# What the jobs of each feature ask its services and leave in the database. Run a command on
# a copy of the database for NAME, and on another copy as behind a pooler that keeps no
# prepared statements. docs/architecture.md says how to write such a test, under "Jobs that
# call a service".
# Usage: jobs_of NAME COMMAND...
#
# beside.sh runs some of them at the same time and shows at the end what each one wrote.
# JOBS_PORTS has two free ports for each run.
jobs_of() {
 local database prepared port ports mine=1
 [[ $second != *" $1 "* ]] || mine=2
 [[ -z $part || $part == "$mine" ]] || return 0
 [[ -z $only || $only == "$1" ]] || return 0
 for prepared in on off; do
  # At another time, for at-time.sh, the first run is enough.
  [[ $prepared == on || -z ${TEST_CLOCK:-} ]] || continue
  database=km_$1_jobs
  [[ $prepared == on ]] || database=${database}_off
  createdb -T postgres "$database"
  psql -X -v ON_ERROR_STOP=1 -d "$database" <<'SQL'
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 SELECT slug,name,'test','oauth',now(),now()
 FROM (VALUES('github','GitHub'),('google-calendar','Google Calendar'),('hardcover','Hardcover'),('hevy','Hevy'),
  ('spotify','Spotify'),('strava','Strava'),('todoist','Todoist'),('whoop','WHOOP')) p(slug,name) ON CONFLICT DO NOTHING;
SQL
  new_port; ports=$port; new_port; ports+=" $port"
  DATABASE_PREPARED_STATEMENTS=$prepared INTEGRATIONS_KMS_KEY=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= \
   JOBS_PORTS=$ports JOBS_OWNER_URL="${migration_url%/*}/$database" \
   JOBS_WORKER_URL="postgres://km_test_worker:$worker_password@127.0.0.1:$PGPORT/$database" \
   beside "$dir" "$database" "${@:2}"
 done
}
# Build before anything runs, so that no test has to share the computer with the compiler.
if [[ $part != 1 ]]; then
 cargo test --locked --manifest-path api/Cargo.toml -p kamille-music --features queue-rehearsal --test jobs --no-run
fi
server_tests=(--lib)
[[ $part == 2 ]] || server_tests+=(--bin kamille-api)
cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --features queue-rehearsal "${server_tests[@]}" --no-run
# Each feature has its place below its name. The names and the empty lines stay, so that two
# people can add theirs at the same time.

# music
# The second run is also the one without insights.
spotify_jobs() {
 SPOTIFY_INSIGHTS=$DATABASE_PREPARED_STATEMENTS SPOTIFY_CLIENT_ID=test SPOTIFY_CLIENT_SECRET=test \
  scripts/fixture-test.sh kamille-music spotify_sync_answers --features queue-rehearsal --test jobs
}
jobs_of spotify spotify_jobs

# connections
HARDCOVER_CLIENT_ID=test HARDCOVER_CLIENT_SECRET=test TODOIST_CLIENT_ID=test TODOIST_CLIENT_SECRET=test \
 jobs_of connections scripts/fixture-test.sh kamille-api connections_jobs --features queue-rehearsal --lib
# All services that a person connects, while the database fails.
first_saves() {
 local name
 for name in GITHUB_APP HARDCOVER SPOTIFY STRAVA TODOIST WHOOP; do
  local -x "${name}_CLIENT_ID=test" "${name}_CLIENT_SECRET=test"
 done
 EMAIL_DELIVERY=off GITHUB_APP_SLUG=example \
  scripts/fixture-test.sh kamille-api a_service_is_connected_although_the_database_fails --features queue-rehearsal --lib
}
jobs_of first_saves first_saves

# books
# The real workers run these jobs, so they need a Redis of their own. Other requests than
# those to the stand-in go to a port where the test only notes them.
books_jobs() (
 # These jobs do not follow the setting yet, so the second run would be the first one again.
 [[ $DATABASE_PREPARED_STATEMENTS == on ]] || exit 0
 password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
 redis_port=${JOBS_PORTS% *}
 proxy=http://127.0.0.1:${JOBS_PORTS#* }
 mkdir "$dir/books"
 printf 'requirepass %s\n' "$password" > "$dir/books/redis.conf"
 redis-server "$dir/books/redis.conf" --bind 127.0.0.1 --port "$redis_port" --dir "$dir/books" --save '' --appendonly no > "$dir/books/log" 2>&1 &
 redis=$!
 stop_redis() { kill "$redis" 2>/dev/null || true; }
 at_exit stop_redis
 redis_answers() { [[ $(REDISCLI_AUTH="$password" redis-cli -h 127.0.0.1 -p "$redis_port" PING 2>/dev/null) == PONG ]]; }
 wait_ready Redis "$redis" "$dir/books/log" redis_answers
 KAMILLE_RUST_PICTURES=1 KAMILLE_RUST_PUSH=1 KAMILLE_JOBS_DATABASE_URL="$JOBS_WORKER_URL" \
  KAMILLE_PUSH_DATABASE_URL="postgres://km_test_push:$push_password@${JOBS_WORKER_URL#*@}" \
  REDIS_URL="redis://:$password@127.0.0.1:$redis_port/0" HTTP_PROXY=$proxy HTTPS_PROXY=$proxy NO_PROXY=127.0.0.1 CARGO_NET_OFFLINE=true \
  EMAIL_DELIVERY=off PROBLEM_ALERTS_EMAIL=off HARDCOVER_CLIENT_ID=fixture HARDCOVER_CLIENT_SECRET=fixture \
  HARDCOVER_CATALOG_TOKEN=catalogue MEDIA_CATALOG_COVERS_DAILY=72 MEDIA_CATALOG_HARDCOVER_DAILY=72 \
  scripts/fixture-test.sh kamille-api books_jobs_answer --features queue-rehearsal --lib
 finished
)
jobs_of books books_jobs
# Renewed tokens have a test of their own, as in health. Its stand-in is part of it.
jobs_of hardcover_tokens env EMAIL_DELIVERY=off HARDCOVER_CLIENT_ID=id HARDCOVER_CLIENT_SECRET=secret \
 scripts/fixture-test.sh kamille-api hardcover_keeps_renewed_tokens --features queue-rehearsal --lib

# watching
# As for books, with the real workers and a Redis. What the clock starts, what the loop does
# and what both do without a key for TMDB run beside each other.
# Usage: watching_jobs NAME PART [SETTING]
watching_jobs() (
 # These jobs do not follow the setting yet, so the second run would be the first one again.
 [[ $DATABASE_PREPARED_STATEMENTS == on ]] || exit 0
 password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
 redis_port=${JOBS_PORTS% *}
 proxy=http://127.0.0.1:${JOBS_PORTS#* }
 mkdir "$dir/$1"
 printf 'requirepass %s\n' "$password" > "$dir/$1/redis.conf"
 redis-server "$dir/$1/redis.conf" --bind 127.0.0.1 --port "$redis_port" --dir "$dir/$1" --save '' --appendonly no > "$dir/$1/log" 2>&1 &
 redis=$!
 stop_redis() { kill "$redis" 2>/dev/null || true; }
 at_exit stop_redis
 redis_answers() { [[ $(REDISCLI_AUTH="$password" redis-cli -h 127.0.0.1 -p "$redis_port" PING 2>/dev/null) == PONG ]]; }
 wait_ready Redis "$redis" "$dir/$1/log" redis_answers
 env "${@:3}" WATCHING_PART="$2" KAMILLE_RUST_PICTURES=1 KAMILLE_RUST_PUSH=1 KAMILLE_JOBS_DATABASE_URL="$JOBS_WORKER_URL" \
  KAMILLE_PUSH_DATABASE_URL="postgres://km_test_push:$push_password@${JOBS_WORKER_URL#*@}" \
  REDIS_URL="redis://:$password@127.0.0.1:$redis_port/0" HTTP_PROXY=$proxy HTTPS_PROXY=$proxy NO_PROXY=127.0.0.1 CARGO_NET_OFFLINE=true \
  EMAIL_DELIVERY=off PROBLEM_ALERTS_EMAIL=off MEDIA_CATALOG_TMDB_DAILY=72 \
  scripts/fixture-test.sh kamille-api watching_jobs_answer --features queue-rehearsal --lib
 finished
)
jobs_of watching watching_jobs watching queue TMDB_API_READ_ACCESS_TOKEN=films
jobs_of watching_loop watching_jobs watching_loop loop TMDB_API_READ_ACCESS_TOKEN=films
jobs_of watching_without_key watching_jobs watching_without_key 'without a key'

# imports
# Usage: import_jobs reading|film [SETTING]. Without the setting Kamille has no key of its own.
import_jobs() (
 # The jobs for films do not follow the setting yet, so the second run would be the first again.
 [[ $1 == reading || $DATABASE_PREPARED_STATEMENTS == on ]] || exit 0
 [[ $# == 1 ]] || export "$2"
 redis_port=${JOBS_PORTS% *} password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
 folder=$dir/imports_$redis_port
 mkdir "$folder"
 printf 'requirepass %s\n' "$password" > "$folder/redis.conf"
 redis-server "$folder/redis.conf" --bind 127.0.0.1 --port "$redis_port" --dir "$folder" --save '' --appendonly no > "$folder/log" 2>&1 &
 redis=$!
 stop_redis() { kill "$redis" 2>/dev/null || true; }
 at_exit stop_redis
 redis_answers() { [[ $(REDISCLI_AUTH="$password" redis-cli -h 127.0.0.1 -p "$redis_port" PING 2>/dev/null) == PONG ]]; }
 wait_ready Redis "$redis" "$folder/log" redis_answers
 EMAIL_DELIVERY=off PROBLEM_ALERTS_EMAIL=off HTTPS_PROXY=http://127.0.0.1:${JOBS_PORTS#* } \
  HARDCOVER_CLIENT_ID=test HARDCOVER_CLIENT_SECRET=test REDIS_URL="redis://:$password@127.0.0.1:$redis_port/0" \
  scripts/fixture-test.sh kamille-api "$1_imports_ask_and_leave_the_same" --features queue-rehearsal --lib
 finished
)
jobs_of reading_imports import_jobs reading HARDCOVER_CATALOG_TOKEN=catalogue
jobs_of reading_imports_without_key import_jobs reading
jobs_of film_imports import_jobs film TMDB_API_READ_ACCESS_TOKEN=films
jobs_of film_imports_without_key import_jobs film

# social

# health
# Each test takes the stand-in and the proxy for its whole process, so each runs alone. The
# first run is followed by one without the services.
health_jobs() {
 local proxy
 # A request that is for none of the stand-ins ends here.
 proxy=${JOBS_PORTS% *}
 local -x EMAIL_DELIVERY=off PROBLEM_ALERTS_EMAIL=off HTTPS_PROXY=http://127.0.0.1:$proxy
 WHOOP_CLIENT_ID=test WHOOP_CLIENT_SECRET=secret \
  GOOGLE_CALENDAR_CLIENT_ID=test GOOGLE_CALENDAR_CLIENT_SECRET=secret "$@"
 [[ $DATABASE_PREPARED_STATEMENTS == off ]] || "$@"
}
jobs_of whoop health_jobs scripts/fixture-test.sh kamille-api whoop_asks_and_leaves_the_same --features queue-rehearsal --lib
jobs_of calendar health_jobs scripts/fixture-test.sh kamille-api calendar_asks_and_leaves_the_same --features queue-rehearsal --lib
jobs_of weather health_jobs scripts/fixture-test.sh kamille-api weather_and_phone_ask_and_leave_the_same --features queue-rehearsal --lib
# This one has its own provider, and its queries do not follow the setting either.
whoop_tokens() {
 [[ $DATABASE_PREPARED_STATEMENTS == off ]] || EMAIL_DELIVERY=off "$@"
}
jobs_of whoop_tokens whoop_tokens scripts/fixture-test.sh kamille-api whoop_keeps_renewed_tokens --features queue-rehearsal --lib

# fitness
# These queries do not follow the setting, so a second run would be the same.
strava_jobs() {
 [[ $DATABASE_PREPARED_STATEMENTS == off ]] || EMAIL_DELIVERY=off "$@"
}
jobs_of strava strava_jobs scripts/fixture-test.sh kamille-api strava_keeps_renewed_tokens --features queue-rehearsal --lib
# What they ask and leave. Hevy adds a job to the queue that REDIS_URL names. The second run is
# one without the settings of Strava.
fitness_jobs() (
 [[ $1 == strava || $DATABASE_PREPARED_STATEMENTS == on ]] || exit 0
 [[ $DATABASE_PREPARED_STATEMENTS == off ]] || export STRAVA_CLIENT_ID=id STRAVA_CLIENT_SECRET=secret
 redis_port=${JOBS_PORTS% *} password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
 folder=$dir/$1_$DATABASE_PREPARED_STATEMENTS
 mkdir "$folder"
 printf 'requirepass %s\n' "$password" > "$folder/redis.conf"
 redis-server "$folder/redis.conf" --bind 127.0.0.1 --port "$redis_port" --dir "$folder" --save '' --appendonly no > "$folder/log" 2>&1 &
 redis=$!
 stop_redis() { kill "$redis" 2>/dev/null || true; }
 at_exit stop_redis
 redis_answers() { [[ $(REDISCLI_AUTH="$password" redis-cli -h 127.0.0.1 -p "$redis_port" PING 2>/dev/null) == PONG ]]; }
 wait_ready Redis "$redis" "$folder/log" redis_answers
 EMAIL_DELIVERY=off PROBLEM_ALERTS_EMAIL=off HTTPS_PROXY=http://127.0.0.1:${JOBS_PORTS#* } \
  REDIS_URL="redis://:$password@127.0.0.1:$redis_port/0" \
  scripts/fixture-test.sh kamille-api "$1_asks_and_leaves_the_same" --features queue-rehearsal --lib
 finished
)
jobs_of hevy fitness_jobs hevy
jobs_of strava_sync fitness_jobs strava

# nutrition
# The pictures need a store, and the check-in a Redis. No mail is sent.
nutrition_jobs() (
 export EMAIL_DELIVERY=off
 S3_ENDPOINT=https://storage.invalid S3_ACCESS_KEY_ID=fixture S3_SECRET_ACCESS_KEY=fixture S3_REGION=test S3_BUCKET=synthetic \
  scripts/fixture-test.sh kamille-api nutrition_jobs --features queue-rehearsal --bin kamille-api
 # The check-in does not follow the setting yet, so a second run would be the same.
 [[ $DATABASE_PREPARED_STATEMENTS == on ]] || exit 0
 redis_port=${JOBS_PORTS% *} password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
 mkdir "$dir/nutrition"
 printf 'requirepass %s\n' "$password" > "$dir/nutrition/redis.conf"
 redis-server "$dir/nutrition/redis.conf" --bind 127.0.0.1 --port "$redis_port" --dir "$dir/nutrition" --save '' --appendonly no > "$dir/nutrition/log" 2>&1 &
 redis=$!
 stop_redis() { kill "$redis" 2>/dev/null || true; }
 at_exit stop_redis
 redis_answers() { [[ $(REDISCLI_AUTH="$password" redis-cli -h 127.0.0.1 -p "$redis_port" PING 2>/dev/null) == PONG ]]; }
 wait_ready Redis "$redis" "$dir/nutrition/log" redis_answers
 JOBS_REDIS_URL="redis://:$password@127.0.0.1:$redis_port/0" \
  scripts/fixture-test.sh kamille-api nutrition_jobs --features queue-rehearsal --lib
 finished
)
jobs_of nutrition nutrition_jobs

# productivity
# Only what saves the tokens of GitHub follows the setting yet.
jobs_of github_tokens env EMAIL_DELIVERY=off scripts/fixture-test.sh kamille-api github_keeps_renewed_tokens --features queue-rehearsal --lib
# The test starts a Redis of its own, for the jobs that add another one to the queue.
productivity_jobs() {
 EMAIL_DELIVERY=off PROBLEM_ALERTS_EMAIL=off \
  GITHUB_APP_SLUG=example \
  TODOIST_CLIENT_ID=todoist-id TODOIST_CLIENT_SECRET=todoist-secret \
  GITHUB_APP_CLIENT_ID=github-id GITHUB_APP_CLIENT_SECRET=github-secret \
  scripts/fixture-test.sh kamille-api productivity_jobs --features queue-rehearsal --lib
}
jobs_of productivity productivity_jobs

# identity

beside_passed
# That was everything of the second part.
if [[ $part == 2 || -n $only ]]; then finished; exit 0; fi

psql -X -v ON_ERROR_STOP=1 -f api/parity/catalog-work.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/letterboxd-work.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/book-imports.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/whoop.sql -f api/parity/strava.sql -f api/parity/spotify.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/library-connections.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/shelf.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/todoist-worker.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/import-dispatch.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/interactive-screen.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/app-reading.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/app-import.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/connector-access.sql
DATABASE_URL=postgres://postgres@127.0.0.1:1/postgres bun --no-env-file api/parity/connector-schema.ts
psql -X -v ON_ERROR_STOP=1 -f api/parity/app-watch.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/app-relationships.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/app-reports.sql
createdb -T postgres km_media
(
  export PGDATABASE=km_media
  bun --no-env-file api/grants.ts | psql -X -v ON_ERROR_STOP=1
  password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
  psql -X -v ON_ERROR_STOP=1 <<SQL
CREATE ROLE km_media_reader LOGIN PASSWORD '$password' IN ROLE kamille_api_reader;
CREATE ROLE km_media_writer LOGIN PASSWORD '$password' IN ROLE kamille_api_writer;
CREATE ROLE km_media_jobs LOGIN PASSWORD '$password' IN ROLE km_test_worker;
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES ('app-watch','Viewer','viewer@example.invalid',now(),now());
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES('connector-private','Synthetic','private@example.invalid',now(),now());
INSERT INTO public."user"(id,name,email,created_at,updated_at)
 SELECT t,t,t||'@example.invalid',now(),now() FROM unnest(ARRAY['gymfriend','gymblocked']) t;
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at)
 SELECT a,b,now(),now() FROM (VALUES ('connector-private','gymfriend'),('gymfriend','connector-private'),('gymblocked','connector-private'),('connector-private','gymblocked')) f(a,b);
INSERT INTO public.user_blocks(blocker_id,blocked_id,created_at) VALUES('gymblocked','connector-private',now());
INSERT INTO public.activities(user_id,provider_slug,source,sport,visibility,created_at,updated_at,start_time,title,notes,calories_kcal)
 SELECT person,slug,'integration','run',vis,now(),now(),'2025-11-02 10:00',title,'hidden',451
 FROM (VALUES ('gymfriend','hevy','followers','Shared'),('gymblocked','hevy','public','Blocked'),('gymfriend','whoop','public','Owner only'),('gymfriend','hevy','private','Private'),('connector-private','strava','private','Strava')) t(person,slug,vis,title);
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,kilojoule,in_bed_milli,awake_milli,workouts,created_at,updated_at)
 VALUES('connector-private','stored','2025-01-02 05:00','-05:00','2025-01-02','SCORED',4184,600000,60000,
 '[{"sportName":"Walk","start":"2025-01-02T13:15:00Z","kilojoule":418.4,"distanceMeter":1200,"privateField":"hidden"}]',now(),now());
-- An earlier cycle on the same day: both are listed and averaged.
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,kilojoule,in_bed_milli,created_at,updated_at)
 VALUES('connector-private','earlier','2025-01-02 02:00','-05:00','2025-01-02','SCORED',41840,1200000,now(),now());
INSERT INTO public.user_preferences(user_id,preferences,created_at,updated_at) VALUES('connector-private','{"timezone":"America/New_York"}',now(),now());
INSERT INTO public.account_feature_flags(user_id,flag,enabled_at) VALUES('connector-private','bowel_movement_tracking',now());
INSERT INTO public.muse_connector_tokens(user_id,token_hash,created_at) VALUES('connector-private','fbceccd792912aef5918a22f6c6a36758d952c23688479353571b8f3fb2b1b74',clock_timestamp() AT TIME ZONE 'UTC');
INSERT INTO public.muse_connector_tokens(user_id,token_hash,scopes,created_at)
 VALUES('app-watch','90cd88e591168449e2adaf8e7abf8dd795af83dae1abbe7a33ec7e6c97863cf6','read',clock_timestamp() AT TIME ZONE 'UTC');
INSERT INTO public."user"(id,name,email,username,image,created_at,updated_at) VALUES ('app_friend','Friend','friend@example.invalid','app_friend','https://example.invalid/friend.jpg',now(),now());
INSERT INTO public.exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000099','app-watch','custom','userbench','Bench','weight_reps',now(),now());
INSERT INTO public.storage_files(id,user_id,bucket,region,key,folder,filename,content_type,size_bytes,source,status,s3_uri,http_url,created_at,updated_at)
SELECT ('61200000-0000-4000-8000-00000000000'||i)::uuid,CASE WHEN i=3 THEN 'app_friend' ELSE 'app-watch' END,
 'fake','us','object-'||i,'app/images/progress','app-progress-photo','image/jpeg',300,'user_upload','verified','s3://fake/'||i,'https://example.invalid/'||i,now(),now()
FROM generate_series(1,3) i;
INSERT INTO public.activities(id,user_id,source,sport,visibility,status,created_at,updated_at,comments_count)
VALUES('17230000-0000-4000-8000-000000000000','app-watch','manual','run','followers','active',now(),now(),0),
('17230000-0000-4000-8000-000000000001','app-watch','manual','walk','private','active',now(),now(),0),
('17230000-0000-4000-8000-000000000002','app_friend','manual','walk','followers','active',now(),now(),0);
UPDATE public.activities SET start_time='2026-02-15 00:00:00.123456',notes='private fixture' WHERE id='17230000-0000-4000-8000-000000000000';
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,fetched_at,detail_fetched_at,created_at,updated_at)
 VALUES ('51700000-0000-4000-8000-000000000010','tv',916572,'Example',now(),now(),now(),now());
INSERT INTO public.screen_titles(id,kind,tmdb_id,title,fetched_at,detail_fetched_at,created_at,updated_at)
 VALUES ('61700000-0000-4000-8000-000000000010','movie',916573,'Tangerine Comet',now(),now(),now(),now());
INSERT INTO public.watch_entries(id,user_id,title_id,kind,status,rating,liked,created_at,updated_at)
 VALUES('61700000-0000-4000-8000-000000000011','connector-private','61700000-0000-4000-8000-000000000010','movie','watched',9,true,now(),now());
INSERT INTO public.watch_logs(user_id,entry_id,watched_on,logged_at,rating,review,created_at,updated_at)
 VALUES('connector-private','61700000-0000-4000-8000-000000000011','2025-02-16',now(),9,repeat('x',600),now(),now());
INSERT INTO public.screen_seasons(id,title_id,season_number,name,fetched_at,episodes_fetched_at)
 VALUES ('61700000-0000-4000-8000-000000000012','51700000-0000-4000-8000-000000000010',1,'Season 1',now(),now());
INSERT INTO public.screen_episodes(title_id,season_id,season_number,episode_number,air_date,fetched_at)
 SELECT '51700000-0000-4000-8000-000000000010','61700000-0000-4000-8000-000000000012',1,n,'2023-01-01',now() FROM generate_series(1,2) AS n;
INSERT INTO public.nutrition_log_entries(id,user_id,local_date,logged_hour,entry_kind,food_name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
 VALUES('61700000-0000-4000-8000-000000000013','connector-private','2025-02-16',11,'quick_add','Lunch',200,20,20,4,2,now(),now());
INSERT INTO public.books(id,hardcover_book_id,title,page_count,created_at,updated_at)
 VALUES('51700000-0000-4000-8000-000000000001',916572,'Example',201,now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('whoop','WHOOP','fitness','oauth',now(),now()) ON CONFLICT DO NOTHING;
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,workouts,created_at,updated_at)
VALUES ('app-watch','77','2026-01-01','+00:00','2026-01-01','SCORED','[{"start":"2026-01-01","sportName":"run"},{"start":"bad stamp"}]',now(),now());
-- Two cycles on the day of a workout. The last one that has a score is the day.
-- On February 15 the last one has none yet.
INSERT INTO public.whoop_cycles(user_id,external_id,start_time,timezone_offset,local_date,strain_state,recovery_score,strain,created_at,updated_at)
VALUES ('app-watch','78','1999-01-01 02:00','+00:00','1999-01-01','SCORED',12,3.5,now(),now()),
 ('app-watch','79','1999-01-01 13:00','+00:00','1999-01-01','SCORED',66,7.5,now(),now()),
 ('app-watch','80','2026-02-15 02:00','+00:00','2026-02-15','SCORED',31,4.5,now(),now()),
 ('app-watch','81','2026-02-15 13:00','+00:00','2026-02-15','PENDING_SCORE',NULL,NULL,now(),now());
INSERT INTO public.exercises(id,user_id,source,external_id,name,tracking_type,created_at,updated_at)
 VALUES('00000000-0000-4000-8000-000000000098','app_friend','custom','otherbench','Hidden name','weight_reps',now(),now());
INSERT INTO public.activities(id,user_id,source,sport,visibility,status,created_at,updated_at,start_time)
VALUES('17230000-0000-4000-8000-000000000004','app-watch','manual','strength','private','active',now(),now(),'1999-01-01');
INSERT INTO public.activity_sets(activity_id,order_index,exercise_name,exercise_id,reps,weight_kg)
VALUES('17230000-0000-4000-8000-000000000004',0,'Exercise Élévation','00000000-0000-4000-8000-000000000098',4,50),
 ('17230000-0000-4000-8000-000000000004',1,'Exercise Row','00000000-0000-4000-8000-000000000098',4,40);
INSERT INTO public.nutrition_foods(user_id,source,external_id,name,barcode,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
VALUES (NULL,'usda','3758153','Catalog','123456789012',10,1,1,0,0,now(),now()),
 ('app-watch','custom',NULL,'Own','0123456789012',10,1,1,0,0,now(),now()),
 ('app_friend','custom',NULL,'Private','123456789012',10,1,1,0,0,now(),now());
UPDATE public.nutrition_foods SET fluid_ml_per_100g=90 WHERE user_id='app-watch' AND name='Own';
INSERT INTO public."user"(id,name,email,username,image,created_at,updated_at) VALUES
 ('cook','Cook','cook@example.invalid','cook','https://example.invalid/cook.jpg',now(),now());
INSERT INTO public.follows(follower_id,followed_id,created_at,updated_at) VALUES ('app-watch','cook',now(),now()),('cook','app-watch',now(),now());
INSERT INTO public.recipes(id,user_id,name,servings,visibility,created_at,updated_at)
SELECT ('19750000-0000-4000-8000-00000000000'||i)::uuid,'cook','Recipe '||i,2,CASE WHEN i=3 THEN 'private' ELSE 'followers' END,now(),now()
FROM generate_series(1,3) i;
INSERT INTO public.recipe_ingredients(recipe_id,position,text,name,food_name,per_100g,grams,calories_kcal,matched,created_at)
VALUES ('19750000-0000-4000-8000-000000000001',0,'1 cup rice','rice','private match','{}',40,30,true,now());
-- A meal and a recipe of an account that only uses the website.
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES('web-photos','Fixture','web-photos@example.invalid',now(),now());
INSERT INTO public.nutrition_log_entries(id,user_id,local_date,logged_hour,entry_kind,food_name,calories_kcal,protein_g,carbs_g,fat_g,fiber_g,created_at,updated_at)
 VALUES('19750000-0000-4000-8000-000000000010','web-photos','2026-01-02',11,'quick_add','Soup',200,20,20,4,2,now(),now());
INSERT INTO public.recipes(id,user_id,name,servings,visibility,created_at,updated_at)
 VALUES('19750000-0000-4000-8000-000000000011','web-photos','Soup',2,'private',now(),now());
SQL
  storage=(S3_ENDPOINT=https://storage.invalid S3_ACCESS_KEY_ID=fixture S3_SECRET_ACCESS_KEY=fixture S3_REGION=test S3_BUCKET=synthetic)
  env -i "${cargo_env[@]}" KM_MEDIA_PORT="$PGPORT" KM_MEDIA_PASSWORD="$password" KM_MEDIA_OWNER_PASSWORD="$(cat "$dir/password")" "${storage[@]}" \
    scripts/fixture-test.sh kamille-api web_photos_until_erased --features queue-rehearsal --bin kamille-api
  env -i "${cargo_env[@]}" KM_MEDIA_PORT="$PGPORT" KM_MEDIA_PASSWORD="$password" "${storage[@]}" \
    scripts/fixture-test.sh kamille-api app_media_without_worker --features queue-rehearsal --bin kamille-api
  psql -X -v ON_ERROR_STOP=1 -f api/parity/whoop-days.sql
  env -i "${cargo_env[@]}" KM_MEDIA_PORT="$PGPORT" KM_MEDIA_PASSWORD="$password" \
    scripts/fixture-test.sh kamille-api whoop_days_everywhere --features queue-rehearsal --bin kamille-api
  psql -X -v ON_ERROR_STOP=1 <<'SQL'
DO $$
BEGIN
 IF (SELECT count(*) FROM public.storage_erasures WHERE file_id IN ('61200000-0000-4000-8000-000000000001','61200000-0000-4000-8000-000000000002'))<>2
    OR EXISTS(SELECT FROM public.storage_files WHERE id='61200000-0000-4000-8000-000000000003' AND deleted_at IS NOT NULL)
 THEN RAISE EXCEPTION 'Progress erasure mismatch'; END IF;
END;
$$;
SQL
)
# A whole import, from the file to the shelf, with the maintenance worker and a
# Redis of its own. https requests would go to a closed port.
createdb -T postgres km_imports
(
  export PGDATABASE=km_imports
  bun --no-env-file api/grants.ts | psql -X -v ON_ERROR_STOP=1
  password=$(bun --no-env-file -e 'console.log(crypto.randomUUID())')
  psql -X -v ON_ERROR_STOP=1 <<SQL
CREATE ROLE km_imports_reader LOGIN PASSWORD '$password' IN ROLE kamille_api_reader;
CREATE ROLE km_imports_writer LOGIN PASSWORD '$password' IN ROLE kamille_api_writer;
CREATE ROLE km_imports_jobs LOGIN PASSWORD '$password' IN ROLE km_test_worker;
SQL
  psql -X -v ON_ERROR_STOP=1 -f api/parity/imports.sql
  redis_port=$(free_port)
  printf 'requirepass %s\n' "$password" > "$dir/redis.conf"
  redis-server "$dir/redis.conf" --bind 127.0.0.1 --port "$redis_port" --dir "$dir" --save '' --appendonly no > "$dir/redis.log" 2>&1 &
  redis=$!
  stop_redis() { kill "$redis" 2>/dev/null || true; }
  at_exit stop_redis
  redis_answers() { [[ $(REDISCLI_AUTH="$password" redis-cli -h 127.0.0.1 -p "$redis_port" PING 2>/dev/null) == PONG ]]; }
  wait_ready Redis "$redis" "$dir/redis.log" redis_answers
  test=public::media::imports::rehearsal::imports_from_start_to_finish
  env -i "${cargo_env[@]}" KM_IMPORTS_PORT="$PGPORT" KM_IMPORTS_PASSWORD="$password" \
    KM_IMPORTS_WORKER_URL="postgres://km_test_worker:$worker_password@127.0.0.1:$PGPORT/km_imports" \
    KM_IMPORTS_REDIS_URL="redis://:$password@127.0.0.1:$redis_port/0" \
    S3_ENDPOINT=https://storage.invalid S3_ACCESS_KEY_ID=fixture S3_SECRET_ACCESS_KEY=fixture S3_REGION=test S3_BUCKET=synthetic \
    HTTPS_PROXY=http://127.0.0.1:1 HARDCOVER_CATALOG_TOKEN=fixture \
    cargo test --locked --manifest-path api/Cargo.toml -p kamille-api --features queue-rehearsal --bin kamille-api "$test" -- --ignored --exact | tee "$dir/imports"
  # A renamed test would select nothing and still pass.
  grep -Fqx "test $test ... ok" "$dir/imports"
  finished
)
psql -X -v ON_ERROR_STOP=1 -f api/parity/health-batch.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/mobile-sync.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/summaries.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/daily-refresh.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/calendar-jobs.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/github-poll.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/github-sync.sql
createdb -T postgres km_todoist
sed -n '2,/^SET LOCAL ROLE/{ /^SET LOCAL ROLE/d; s/^SET LOCAL timezone/SET timezone/; p; }' api/parity/todoist-worker.sql | psql -X -v ON_ERROR_STOP=1 -d km_todoist
psql -X -v ON_ERROR_STOP=1 -d km_todoist <<'SQL'
SET timezone TO 'UTC';
UPDATE public.integration_credentials SET access_token_enc='vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L',
 access_token_iv='Pd7i4iMz4P+4kM+L',expires_at=now()+interval '1 hour'
 WHERE account_id IN (SELECT id FROM public.integration_accounts WHERE user_id='td-sync');
INSERT INTO public.task_projects(user_id,name,created_at,updated_at) VALUES('td-sync','Local',now(),now());
SQL
INTEGRATIONS_KMS_KEY=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
 scripts/fixture-test.sh kamille-api todoist_round_trip --features queue-rehearsal --lib
psql -X -v ON_ERROR_STOP=1 -d km_todoist <<'SQL'
DO $verify$
BEGIN
 ASSERT (SELECT count(*)=1 FROM public.integration_sync_runs WHERE status='error');
 ASSERT (SELECT count(*)=1 FROM public.integration_sync_runs WHERE status='ok');
 ASSERT (SELECT count(*)=4 FROM public.todoist_links WHERE user_id='td-sync');
 ASSERT (SELECT count(*)=1 FROM public.tasks WHERE user_id='td-sync' AND due_time='12:30:00');
 -- This zone is stored as a city, so that the time goes back to Todoist unchanged.
 ASSERT (SELECT count(*)=1 FROM public.tasks WHERE user_id='td-sync' AND due_date='2026-07-02' AND due_time='00:30:00' AND due_timezone='Europe/Brussels');
 ASSERT (SELECT count(*)=1 FROM public.todoist_comments WHERE user_id='td-sync' AND content='note');
 ASSERT (SELECT count(*)=1 FROM public.task_view_options WHERE user_id='td-sync' AND sorted_by='priority');
 ASSERT (SELECT count(*)=1 FROM public.todoist_karma_days WHERE user_id='td-sync' AND karma=500);
END $verify$;
SQL
createdb -T postgres km_refresh
psql -X -v ON_ERROR_STOP=1 -v password="$worker_password" -d km_refresh -f api/parity/todoist-refresh.sql
# One test in the library, and the whole module of the API, whatever its tests are called.
refresh() {
 INTEGRATIONS_KMS_KEY=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= TODOIST_CLIENT_ID=fixture TODOIST_CLIENT_SECRET=fixture \
  PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
  scripts/fixture-test.sh kamille-api "$1" --features queue-rehearsal "${@:2}"
}
refresh todoist_refresh_by_a_sync_job --lib
refresh public::week::todoist::client::rehearsal:: --bin kamille-api
createdb -T postgres km_shelf
sed -n '/^INSERT INTO public."user"/,/^INSERT INTO public.books/p' api/parity/shelf.sql | psql -X -v ON_ERROR_STOP=1 -d km_shelf
psql -X -v ON_ERROR_STOP=1 -d km_shelf <<'SQL'
SET timezone TO 'UTC';
UPDATE public.integration_credentials SET access_token_enc='vEwOaMN0Yssxzxs1VyZT0zmJYm8QZ8KTM5vIjl1L',
 access_token_iv='Pd7i4iMz4P+4kM+L',expires_at=now()+interval '1 hour'
 WHERE account_id IN (SELECT id FROM public.integration_accounts WHERE user_id='shelf');
INSERT INTO public.reading_entries(user_id,book_id,status,visibility,added_at,created_at,updated_at)
 SELECT 'shelf',id,'read','private','2026-01-02',now(),now() FROM public.books WHERE hardcover_book_id=99;
SQL
INTEGRATIONS_KMS_KEY=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
 scripts/fixture-test.sh kamille-api shelf_round_trip --features queue-rehearsal --lib
psql -X -v ON_ERROR_STOP=1 -d km_shelf <<'SQL'
DO $verify$
BEGIN
 ASSERT (SELECT count(*)=2 FROM public.integration_sync_runs WHERE status='ok' AND failed_count=0);
 ASSERT (SELECT count(*)=2 FROM public.reading_entries WHERE user_id='shelf' AND deleted_at IS NULL);
 ASSERT (SELECT count(*)=1 FROM public.reading_sessions WHERE user_id='shelf' AND deleted_at IS NULL);
 ASSERT (SELECT count(*)=3 FROM public.reading_links WHERE user_id='shelf');
END $verify$;
SQL
createdb -T postgres km_spotify
psql -X -v ON_ERROR_STOP=1 -d km_spotify <<'SQL'
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES('spotify','Fixture','spotify@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('spotify','Spotify','music','oauth',now(),now()) ON CONFLICT DO NOTHING;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,status,scopes,created_at,updated_at)
 VALUES('spotify','spotify','connected','{user-library-read}',now(),now()) RETURNING id),
s AS (INSERT INTO public.integration_sync_state(account_id,mode,created_at,updated_at) SELECT id,'polling',now(),now() FROM a),
f AS (INSERT INTO public.spotify_feed_settings(account_id,enabled_at) SELECT id,now()-interval '1 day' FROM a)
INSERT INTO public.integration_credentials(account_id,kind,access_token_iv,refresh_token_iv,refresh_token_enc,created_at,updated_at)
 SELECT id,'oauth','old','AAAAAAAAAAAAAAAA','qM44STgSDkN1K6Oh34D1SLEZyPcJIQxveQ0EPf4EsA==',now(),now() FROM a;
SQL
SPOTIFY_INSIGHTS=on PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
 scripts/fixture-test.sh kamille-music spotify_round_trip --features queue-rehearsal --lib
psql -X -v ON_ERROR_STOP=1 -d km_spotify <<'SQL'
DO $verify$
BEGIN
 ASSERT (SELECT count(*)=2 FROM public.integration_sync_runs WHERE status='ok' AND failed_count=0);
 ASSERT (SELECT count(*)=1 FROM public.spotify_plays);
 ASSERT (SELECT count(*)=8 FROM public.spotify_list_entries);
 ASSERT (SELECT count(*)=2 FROM public.spotify_playlist_owners);
 ASSERT (SELECT count(*)=3 FROM public.spotify_playlist_tracks WHERE NOT staged);
 ASSERT (SELECT count(*)=1 FROM public.spotify_playlist_additions WHERE playlist_id='p');
 ASSERT NOT EXISTS(SELECT FROM public.spotify_playlist_additions WHERE playlist_id<>'p');
 ASSERT (SELECT access='refused' FROM public.spotify_playlist_reads WHERE playlist_id='z');
END $verify$;
SQL
# The round trips of the single services
createdb -T postgres km_strava
psql -X -v ON_ERROR_STOP=1 -d km_strava <<'SQL'
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES('strava','Fixture','strava@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('strava','Strava','fitness','oauth',now(),now()) ON CONFLICT DO NOTHING;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('strava','strava','connected',now(),now()) RETURNING id)
INSERT INTO public.integration_credentials(account_id,kind,access_token_iv,refresh_token_iv,refresh_token_enc,created_at,updated_at)
 SELECT id,'oauth','old','AAAAAAAAAAAAAAAA','qM44STgSDkN1K6Oh34D1SLEZyPcJIQxveQ0EPf4EsA==',now(),now() FROM a;
SQL
PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
 scripts/fixture-test.sh kamille-api strava_round_trip --features queue-rehearsal --lib
psql -X -v ON_ERROR_STOP=1 -d km_strava <<'SQL'
DO $verify$
BEGIN
 ASSERT (SELECT count(*)=2 FROM public.integration_sync_runs WHERE status='ok' AND failed_count=0);
 ASSERT (SELECT visibility='private' AND sport='hike' FROM public.activities WHERE user_id='strava');
 ASSERT (SELECT detail_json#>>'{streams,altitude,data,1}'='90' FROM public.strava_activities WHERE user_id='strava');
 ASSERT (SELECT count(*)=1 FROM public.strava_activity_comments WHERE user_id='strava');
 ASSERT (SELECT count(*)=1 FROM public.strava_activity_kudos WHERE user_id='strava');
 ASSERT (SELECT count(*)=1 FROM public.strava_activity_photos WHERE user_id='strava');
 ASSERT (SELECT NOT is_public AND status='verified' FROM public.storage_files WHERE user_id='strava');
END $verify$;
SQL
createdb -T postgres km_whoop
psql -X -v ON_ERROR_STOP=1 -d km_whoop <<'SQL'
INSERT INTO public."user"(id,name,email,created_at,updated_at) VALUES('whoop','Fixture','whoop@example.invalid',now(),now());
INSERT INTO public.integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
 VALUES('whoop','Whoop','fitness','oauth',now(),now()) ON CONFLICT DO NOTHING;
WITH a AS (INSERT INTO public.integration_accounts(user_id,provider_slug,status,created_at,updated_at)
 VALUES('whoop','whoop','connected',now(),now()) RETURNING id)
INSERT INTO public.integration_credentials(account_id,kind,access_token_iv,refresh_token_iv,refresh_token_enc,created_at,updated_at)
 SELECT id,'oauth','old','AAAAAAAAAAAAAAAA','qM44STgSDkN1K6Oh34D1SLEZyPcJIQxveQ0EPf4EsA==',now(),now() FROM a;
SQL
PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
 scripts/fixture-test.sh kamille-api whoop_round_trip --features queue-rehearsal --lib
psql -X -v ON_ERROR_STOP=1 -d km_whoop <<'SQL'
DO $verify$
BEGIN
 ASSERT (SELECT local_date='2026-12-28' AND strain=11.2345 AND recovery_score=78 AND workouts#>>'{0,sportName}'='strength'
   FROM public.whoop_cycles WHERE user_id='whoop');
 ASSERT (SELECT count(*)=2 AND sum(change_count)=1 FROM public.integration_sync_runs WHERE status='ok');
END $verify$;
SQL
createdb -T postgres km_github
psql -X -v ON_ERROR_STOP=1 -d km_github -f api/parity/github-roundtrip.sql
createdb -T postgres km_consumers
psql -X -v ON_ERROR_STOP=1 -d km_consumers -f api/parity/consumers.sql
createdb -T postgres km_hevy
psql -X -v ON_ERROR_STOP=1 -d km_hevy -f api/parity/hevy-export.sql
psql -X -v ON_ERROR_STOP=1 -d km_hevy -f api/parity/hevy-import.sql
PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
 scripts/fixture-test.sh kamille-api hevy_export_round_trip --features queue-rehearsal --lib
psql -X -v ON_ERROR_STOP=1 -d km_hevy <<'SQL'
INSERT INTO public.kamille_api_sync_jobs(account_id,generation,reason)
 SELECT id,gen_random_uuid(),'manual' FROM public.integration_accounts WHERE user_id='h';
WITH entry AS (
 INSERT INTO public.fitness_progress_entries(user_id,recorded_at,origin,notes,created_at,updated_at)
 VALUES('h','2026-03-03','kamille','private',now(),now()) RETURNING id)
 INSERT INTO public.fitness_progress_measurements(entry_id,name,kind,value,unit,created_at)
 SELECT id,name,kind,v,unit,now() FROM entry CROSS JOIN (VALUES('Chest','length',90,'cm'),('Custom','custom',123,'test')) m(name,kind,v,unit);
SQL
PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
 scripts/fixture-test.sh kamille-api hevy_import_round_trip --features queue-rehearsal --lib
psql -X -v ON_ERROR_STOP=1 -d km_hevy <<'SQL'
DO $verify$
BEGIN
 ASSERT EXISTS(SELECT FROM public.integration_sync_runs WHERE trigger='manual' AND status='ok' AND change_count=5);
 ASSERT (SELECT count(*)=2 FROM public.activities WHERE provider_slug='hevy' AND user_id='h');
 ASSERT EXISTS(SELECT FROM public.exercises WHERE source='hevy' AND name='Squat (Barbell)' AND equipment='barbell');
 ASSERT EXISTS(SELECT FROM public.fitness_progress_entries e JOIN public.fitness_progress_measurements m ON m.entry_id=e.id
   WHERE e.user_id='h' AND e.notes='private' AND m.name='Custom' AND e.external_id='2026-03-03');
END $verify$;
SQL
createdb -T postgres km_calendar
psql -X -v ON_ERROR_STOP=1 -d km_calendar -f api/parity/calendar-roundtrip.sql
INTEGRATIONS_KMS_KEY=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= \
 PROBE_PG_PASSWORD="$worker_password" PROBE_PG_PORT="$PGPORT" \
 scripts/fixture-test.sh kamille-api calendar_round_trip --features queue-rehearsal --lib
psql -X -v ON_ERROR_STOP=1 -d km_calendar <<'SQL'
DO $verify$
BEGIN
 ASSERT (SELECT count(*)=2 AND bool_and(user_id='cal') FROM public.calendar_events);
 ASSERT (SELECT count(*)=2 AND bool_and(status='ok') AND sum(change_count)=3
         AND sum((stats->>'skipped')::int)=2 FROM public.integration_sync_runs);
 ASSERT NOT EXISTS(SELECT FROM public.integration_credentials WHERE access_token_enc='renewed' OR refresh_token_enc='rotated');
END $verify$;
SQL
psql -X -v ON_ERROR_STOP=1 -f api/parity/social-cleanup.sql
# Build before the workers and their clocks start.
(cd api && cargo build --locked -p kamille-api --example queue_probe &&
 cargo test --locked -p kamille-api --bin kamille-api --no-run)
psql -X -v ON_ERROR_STOP=1 -f api/parity/maintenance.sql
psql -X -v ON_ERROR_STOP=1 -f api/parity/food-pictures.sql
PROBE_PUSH_PASSWORD="$push_password" PROBE_PG_PORT="$PGPORT" PROBE_PG_PASSWORD="$worker_password" bun --no-env-file web/scripts/queue-interop.ts
# -b shows the statement that failed.
psql -X -b -v ON_ERROR_STOP=1 -f api/parity/maintenance-check.sql
psql -X -b -v ON_ERROR_STOP=1 -f api/parity/push-check.sql

psql -X -v ON_ERROR_STOP=1 -d km_github <<'SQL'
DO $test$
BEGIN
 ASSERT (SELECT count(*)=2 AND sum(count)=4 FROM public.github_activity WHERE kind='commit' AND user_id='gh');
 ASSERT EXISTS(SELECT FROM public.github_activity WHERE repo_id='private' AND count=2);
 ASSERT EXISTS(SELECT FROM public.integration_sync_state WHERE cursor->>'backfillDoneAt' IS NOT NULL AND last_status='ok');
 ASSERT (SELECT count(*)=3 AND bool_and(r.status='ok') FROM public.integration_sync_runs r
   JOIN public.integration_accounts a ON a.id=r.account_id WHERE a.user_id='gh');
 ASSERT EXISTS(SELECT FROM public.integration_sync_runs WHERE trigger='manual' AND stats ? 'retryAt');
END $test$;
SQL
psql -X -v ON_ERROR_STOP=1 -d km_hevy <<'SQL'
DO $verify$
BEGIN
 ASSERT EXISTS(SELECT FROM public.hevy_workout_exports WHERE status='sent' AND hevy_workout_id='accepted' AND sent_revision=revision);
 ASSERT EXISTS(SELECT FROM public.hevy_workout_exports WHERE status='pending' AND attempts=1 AND post_attempted_at IS NOT NULL AND next_attempt_at IS NOT NULL);
 ASSERT EXISTS(SELECT FROM public.hevy_workout_exports WHERE status='failed' AND hevy_missing_at IS NOT NULL AND permanent AND hevy_workout_id='removed');
 ASSERT EXISTS(SELECT FROM public.hevy_exercise_links WHERE hevy_template_id='777' AND claim_token IS NULL);
END $verify$;
SQL
finished

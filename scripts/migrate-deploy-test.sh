#!/usr/bin/env bash
# Rehearse migrate-deploy on a disposable cluster. Ignore existing database settings.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
if [[ -d /opt/homebrew/opt/postgresql@16/bin ]]; then
  export PATH="/opt/homebrew/opt/postgresql@16/bin:$PATH"
elif [[ -d /usr/lib/postgresql/16/bin ]]; then
  export PATH="/usr/lib/postgresql/16/bin:$PATH"
fi
dir=$(mktemp -d /tmp/km-deploy.XXXXXXXX)
cleanup() {
  if [[ -f "$dir/db/postmaster.pid" ]]; then
    pg_ctl -D "$dir/db" -m immediate -w stop >/dev/null || return 1
  fi
  rm -rf -- "$dir"
}
trap cleanup EXIT
port=$(bun --no-env-file -e 'const s=Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(s.port); s.stop()')
password=$(openssl rand -hex 24)
printf '%s\n' "$password" >"$dir/password"
initdb -D "$dir/db" -U postgres --pwfile="$dir/password" -A scram-sha-256 -E UTF8 --no-locale >/dev/null
pg_ctl -D "$dir/db" -l "$dir/log" -o "-h 127.0.0.1 -p $port -c unix_socket_directories=''" -w start >/dev/null
clean=(env -i LC_ALL=C PGCONNECT_TIMEOUT=5)
connection=(PGHOST=127.0.0.1 "PGPORT=$port" PGUSER=postgres "PGPASSWORD=$password")
sql() { "${clean[@]}" "${connection[@]}" "PATH=$PATH" PGDATABASE="$1" psql -XAtqw -v ON_ERROR_STOP=1 "${@:2}"; }

# Lay out the files as in the API image.
cargo build --locked --manifest-path api/Cargo.toml -p kamille-api --bin kamille-migrate
catalog=web/src/lib/fitness/catalog
mkdir -p "$dir/bin" "$dir/app/api/grants" "$dir/app/$catalog"
cp api/target/debug/kamille-migrate "$dir/bin/"
cp scripts/provision.sh "$dir/bin/provision"
cp scripts/migrate-deploy.sh "$dir/bin/migrate-deploy"
chmod 755 "$dir/bin/provision" "$dir/bin/migrate-deploy"
cp -R api/migrations "$dir/app/api/"
cp api/grants/{auth,jobs}.sql "$dir/app/api/grants/"
bun --no-env-file api/grants.ts >"$dir/app/api/grants/reader.sql"
bun --no-env-file api/writer-grants.ts >"$dir/app/api/grants/writer.sql"
cp "$catalog/exercises.json" "$dir/app/$catalog/"
cd "$dir/app"

# The command gets one connection variable and must never print it.
deploy() {
  local status=0
  "${clean[@]}" "PATH=$dir/bin:$PATH" "${@:2}" \
    KAMILLE_MIGRATION_DATABASE_URL="postgresql://postgres:$password@127.0.0.1:$port/$1" \
    migrate-deploy >"$dir/out" 2>&1 || status=$?
  if grep -qF "$password" "$dir/out"; then echo "Printed a secret" >&2; exit 1; fi
  return "$status"
}
fail() { echo "$1" >&2; cat "$dir/out" >&2; exit 1; }
succeeds() {
  deploy "$@" || fail "Deploy failed on $1"
  grep -qx 'Applied the migrations, exercise catalog and grants of this release' "$dir/out" || fail "Missing summary"
}
# The first argument is the expected message. A failure never reports success.
rejects() {
  if deploy "${@:2}"; then fail "Expected a failure: $1"; fi
  grep -qF "$1" "$dir/out" || fail "Expected: $1"
  if grep -q 'grants of this release' "$dir/out"; then fail "Reported success"; fi
}
# Every definition and privilege, all logins and the physical catalog rows.
schema() {
  "${clean[@]}" "${connection[@]}" "PATH=$PATH" pg_dump -w --schema-only "$1" | sed -E '/^\\(un)?restrict /d'
}
state() {
  schema "$1"
  sql "$1" -c 'SELECT version, checksum, installed_on, success FROM public._sqlx_migrations ORDER BY 1' \
    -c 'SELECT xmin, xmax, ctid, e.* FROM public.exercises e ORDER BY id' \
    -c 'SELECT * FROM pg_authid ORDER BY oid' -c 'SELECT * FROM pg_auth_members ORDER BY oid' \
    -c 'SELECT * FROM pg_db_role_setting ORDER BY 1, 2'
}
unchanged() {
  state "$1" >"$dir/after"
  cmp "$dir/before" "$dir/after" || { echo "Changed $1: $2" >&2; exit 1; }
}

# Without the logins nothing starts, not even on an empty database.
sql postgres -c 'CREATE DATABASE installed' -c 'CREATE DATABASE fresh'
rejects 'Role km_jobs does not exist' fresh
sql postgres -c 'CREATE ROLE km_jobs LOGIN'
rejects 'Role km_push does not exist' fresh
rejects 'Role other_push does not exist' fresh KAMILLE_PUSH_ROLE=other_push
rejects 'KAMILLE_JOBS_ROLE and KAMILLE_PUSH_ROLE must differ' fresh KAMILLE_PUSH_ROLE=km_jobs
[[ $(sql fresh -c 'SELECT count(*) FROM pg_class WHERE relnamespace = 2200') == 0 ]]
[[ $(sql fresh -c "SELECT count(*) FROM pg_roles WHERE rolname LIKE 'k%' AND rolname <> 'km_jobs'") == 0 ]]

# A first install creates the logins. Repeating the deploy step changes nothing.
"${clean[@]}" "${connection[@]}" "PATH=$dir/bin:$PATH" PGDATABASE=installed \
  KAMILLE_MIGRATION_DATABASE_URL="postgresql://postgres:$password@127.0.0.1:$port/installed" \
  DB_READER_PASSWORD=r DB_WRITER_PASSWORD=w DB_AUTH_PASSWORD=a DB_JOBS_PASSWORD=j DB_PUSH_PASSWORD=p \
  provision >"$dir/out" 2>&1 || fail "Provisioning failed"
state installed >"$dir/before"
succeeds installed
grep -qx 'Catalog added or updated 0 exercises and retired 0' "$dir/out" || fail "Unexpected catalog changes"
unchanged installed 'repeated deploy'
echo "Verified an unchanged installation"

# The same step on an empty database gives the schema and grants of a first install.
succeeds fresh
schema installed >"$dir/installed.sql"
schema fresh >"$dir/fresh.sql"
cmp "$dir/installed.sql" "$dir/fresh.sql"
state fresh >"$dir/before"
succeeds fresh
unchanged fresh 'second deploy'
echo "Verified an empty database"

# Only catalog rows that differ are written, whichever column differs.
content() {
  sql installed -c "SELECT external_id, name, aliases, tracking_type, equipment, primary_muscles,
    secondary_muscles, instructions, deleted_at FROM public.exercises WHERE external_id<>'former' ORDER BY 1"
}
content >"$dir/content"
sql installed <<'SQL'
CREATE FUNCTION pg_temp.nth(n int) RETURNS text LANGUAGE sql AS
 $$SELECT external_id FROM public.exercises WHERE external_id<>'3_4_Sit-Up' ORDER BY external_id OFFSET n LIMIT 1$$;
UPDATE public.exercises SET aliases='{Earlier}' WHERE external_id=pg_temp.nth(10);
UPDATE public.exercises SET equipment=CASE equipment WHEN 'other' THEN 'none' ELSE 'other' END WHERE external_id=pg_temp.nth(11);
UPDATE public.exercises SET primary_muscles='{neck,other}' WHERE external_id=pg_temp.nth(12);
UPDATE public.exercises SET secondary_muscles='{neck,other}' WHERE external_id=pg_temp.nth(13);
UPDATE public.exercises SET instructions='Earlier' WHERE external_id=pg_temp.nth(14);
UPDATE public.exercises SET tracking_type=CASE tracking_type WHEN 'reps_only' THEN 'weight_reps' ELSE 'reps_only' END
 WHERE external_id=pg_temp.nth(15);
UPDATE public.exercises SET name='Earlier name' WHERE external_id='3_4_Sit-Up';
UPDATE public.exercises SET deleted_at=now() WHERE external_id=(SELECT max(external_id) FROM public.exercises);
INSERT INTO public.exercises(source,external_id,name,tracking_type,created_at,updated_at)
 VALUES('catalog','former','Former','reps_only',now(),now());
CREATE TABLE public.kept AS SELECT id, xmin::text AS version, updated_at FROM public.exercises;
SQL
succeeds installed
grep -qx 'Catalog added or updated 8 exercises and retired 1' "$dir/out" || fail "Unexpected catalog changes"
[[ $(sql installed -c 'SELECT count(*) FROM public.exercises e JOIN public.kept k USING(id)
  WHERE e.xmin::text<>k.version OR e.updated_at<>k.updated_at') == 9 ]]
content | cmp "$dir/content" -
sql installed -c 'DROP TABLE public.kept'
state installed >"$dir/before"
succeeds installed
unchanged installed 'deploy after catalog changes'

# A database from a later release is refused before any change.
sql installed -c "INSERT INTO public._sqlx_migrations(version,description,success,checksum,execution_time)
  VALUES(9999,'later',true,'x',0)"
state installed >"$dir/before"
rejects 'Missing SQLx migration 9999' installed
unchanged installed 'unknown migration'
sql installed -c 'DELETE FROM public._sqlx_migrations WHERE version=9999'
echo "Verified an unknown migration"

# The advisory lock has a limit. A holder that finishes in time only delays.
hold() {
  "${clean[@]}" "${connection[@]}" "PATH=$PATH" PGDATABASE=installed PGAPPNAME=holder \
    psql -XAtwc "SELECT pg_advisory_lock(831144221,1)" -c "SELECT pg_sleep($1)" >/dev/null 2>&1 &
  holder=$!
  for _ in {1..50}; do
    [[ $(sql installed -c "SELECT count(*) FROM pg_locks WHERE locktype='advisory' AND granted") == 0 ]] || return 0
    sleep .1
  done
  echo "The lock holder did not start" >&2
  exit 1
}
state installed >"$dir/before"
hold 60
SECONDS=0
rejects 'timed out waiting for another migration to finish' installed KAMILLE_MIGRATION_LOCK_SECONDS=1
((SECONDS < 15)) || { echo "The lock wait took $SECONDS seconds" >&2; exit 1; }
unchanged installed 'held lock'
sql installed -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE application_name='holder'" >/dev/null
wait "$holder" || true
hold 2
succeeds installed KAMILLE_MIGRATION_LOCK_SECONDS=30
wait "$holder"
rejects 'KAMILLE_MIGRATION_LOCK_SECONDS must be from 1 to 3600' installed KAMILLE_MIGRATION_LOCK_SECONDS=0
echo "Verified the migration lock"

# New migrations with failing grants are not a success. A repeat finishes the job.
next=$(printf '%04d' "$(sql installed -c 'SELECT max(version)+1 FROM public._sqlx_migrations')")
printf '%s\n' 'CREATE TABLE public.release_probe(id integer);' >"api/migrations/${next}_probe.sql"
sql installed -c 'GRANT SELECT ON public.tasks TO km_writer'
rejects 'Failed writer.sql SQLSTATE P0001: Unexpected writer table' installed
grep -qx 'The migrations are applied but the grants are incomplete' "$dir/out" || fail "Unclear grant failure"
[[ $(sql installed -c "SELECT to_regclass('public.release_probe') IS NOT NULL") == t ]]
sql installed -c 'REVOKE SELECT ON public.tasks FROM km_writer'
succeeds installed

# The deploy holds the migration lock until its last grant. Another session
# that keeps a table of auth.sql in use makes that file fail after the limit.
"${clean[@]}" "${connection[@]}" "PATH=$PATH" PGDATABASE=installed PGAPPNAME=reader \
  psql -XAtwc 'BEGIN; LOCK TABLE kamille_auth.erasures IN ACCESS SHARE MODE; SELECT pg_sleep(60)' >/dev/null 2>&1 &
holder=$!
until [[ $(sql installed -c "SELECT count(*) FROM pg_locks WHERE relation='kamille_auth.erasures'::regclass AND granted") == 1 ]]; do sleep .1; done
rejects 'Failed auth.sql SQLSTATE 55P03' installed &
deploying=$!
blocked=
for _ in {1..100}; do
  blocked=$(sql installed -c "SELECT count(*) FROM pg_locks held JOIN pg_locks waiting USING(pid)
    WHERE held.locktype='advisory' AND held.granted
      AND waiting.relation='kamille_auth.erasures'::regclass AND NOT waiting.granted")
  [[ $blocked == 0 ]] || break
  sleep .1
done
[[ $blocked == 1 ]] || { echo "The migration lock was not held during the grants" >&2; exit 1; }
wait "$deploying"
sql installed -c "SELECT pg_terminate_backend(pid) FROM pg_stat_activity WHERE application_name='reader'" >/dev/null
wait "$holder" || true
succeeds installed

# A failure in the last file is not a success either.
sql installed -c 'ALTER FUNCTION public.kamille_worker_prune(text) RENAME TO parity_prune'
rejects 'Failed jobs.sql SQLSTATE 42883' installed
sql installed -c 'ALTER FUNCTION public.parity_prune(text) RENAME TO kamille_worker_prune'
succeeds installed
echo "Verified failed and repeated grants"

# Logins that the workers would refuse are rejected before their grants change.
sql installed -c 'CREATE ROLE new_worker LOGIN'
state installed >"$dir/before"
refuses() {
  rejects "$@"
  unchanged installed "$1"
}
refuses 'Role km_writer is not a plain login without memberships' installed KAMILLE_JOBS_ROLE=km_writer
mixed='can already run functions of the other worker login. Are the two names swapped?'
refuses "Role km_push $mixed" installed KAMILLE_JOBS_ROLE=km_push KAMILLE_PUSH_ROLE=km_jobs
refuses "Role km_push $mixed" installed KAMILLE_JOBS_ROLE=km_push KAMILLE_PUSH_ROLE=new_worker
refuses "Role km_jobs $mixed" installed KAMILLE_JOBS_ROLE=new_worker KAMILLE_PUSH_ROLE=km_jobs
sql installed -c 'GRANT CREATE ON SCHEMA public TO new_worker'
state installed >"$dir/before"
refuses 'Role new_worker can create objects in the public schema' installed KAMILLE_JOBS_ROLE=new_worker
sql installed -c 'REVOKE CREATE ON SCHEMA public FROM new_worker' -c 'GRANT SELECT (id) ON public.tasks TO new_worker'
state installed >"$dir/before"
refuses 'Role new_worker has direct access to tables' installed KAMILLE_PUSH_ROLE=new_worker
echo "Verified unsafe worker logins"

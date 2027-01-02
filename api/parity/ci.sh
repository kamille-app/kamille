#!/usr/bin/env bash
# Accept no external database URL or credentials. Everything runs on a cluster, a Redis
# and ports of this run alone, so several checkouts can run this at the same time.
set -euo pipefail
cd "$(dirname "$0")/../.."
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
clean=(env -i "PATH=$PATH" LC_ALL=C TZ=UTC NODE_ENV=test)
scratch=$(mktemp -d /tmp/kamille-direct.XXXXXXXX)
runner=
rust_pid=
redis_pid=
cleanup() {
  beside_stop
  for pid in "$runner" "$rust_pid" "$redis_pid"; do
    if [[ -n $pid ]]; then
      kill "$pid" 2>/dev/null || true
      wait "$pid" 2>/dev/null || true
    fi
  done
  if [[ -f "$scratch/data/postmaster.pid" ]]; then
    "${clean[@]}" pg_ctl -D "$scratch/data" -m fast -w stop || return 1
  fi
  rm -rf -- "$scratch"
}
at_exit cleanup
answers= connections=
if [[ $# == 2 && $1 == --answers && -f api/server/tests/direct/$2_answers.rs ]]; then
  answers=$2
elif [[ $# == 2 && $1 == --connections && -f api/server/tests/connections/$2.rs ]]; then
  connections=$2
elif [[ $# != 1 || ( $1 != --direct-only && $1 != --local ) ]]; then
  echo "Run with --local (full suite), --direct-only, --answers NAME (only direct/NAME_answers.rs)" \
    "or --connections NAME (only connections/NAME.rs)." >&2
  exit 1
fi
[[ $(initdb --version) == *" 16."* ]] || { echo "Use PostgreSQL 16." >&2; exit 1; }
owner_password=$("${clean[@]}" openssl rand -hex 24)
printf '%s\n' "$owner_password" >"$scratch/password"
"${clean[@]}" initdb -U kamille_parity_owner -D "$scratch/data" --no-locale --encoding=UTF8 \
  -A scram-sha-256 --pwfile="$scratch/password"
start_postgres "$scratch/data" "$scratch/postgres.log" "-k $scratch -c max_connections=300" "${clean[@]}"
"${clean[@]}" PGPASSWORD="$owner_password" createdb -w -h "$scratch" -p "$postgres_port" -U kamille_parity_owner kamille_api_test
db=127.0.0.1:$postgres_port/kamille_api_test
owner_url="postgresql://kamille_parity_owner:$owner_password@$db"
# The tests connect to this cluster, each with the login it needs.
clean+=("PARITY_DB_PORT=$postgres_port")
psql_ci=("${clean[@]}" PGCONNECT_TIMEOUT=5 psql -X -w -v ON_ERROR_STOP=1)
owner=("${psql_ci[@]}" -d "$owner_url")

# Fail before DDL if this is a different or reused database.
fresh=$("${owner[@]}" -At <<'SQL'
SELECT current_database() = 'kamille_api_test'
   AND current_user = 'kamille_parity_owner'
   AND current_setting('server_version_num')::int / 10000 = 16
   AND to_regnamespace('kamille_auth') IS NULL
   AND NOT EXISTS (SELECT FROM pg_database WHERE datname IN ('kamille_parity_jobs','kamille_parity_connections'))
   AND NOT EXISTS (SELECT FROM pg_roles WHERE starts_with(rolname, 'kamille_parity_') AND rolname<>current_user)
   AND NOT EXISTS (SELECT 1 FROM pg_class WHERE relnamespace = 'public'::regnamespace)
   AND NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname IN (
     'kamille_api_reader', 'kamille_parity_reader', 'kamille_api_writer', 'kamille_parity_writer'
   ));
SQL
)
if [[ $fresh != t ]]; then
  echo "Expected a fresh Postgres 16 database." >&2
  exit 1
fi

# Compile once, before the time-sensitive fixtures. Tests in a folder `tests` bring every
# program of their package, so kamille-migrate comes with them. Execute only artifacts
# from this build, without leaking caller credentials into a test process or
# waiting for a second Cargo lock while mock replies are outstanding.
cargo test --locked --manifest-path api/Cargo.toml --workspace --features queue-rehearsal \
  --bin kamille-api --lib --test '*' \
  --message-format=json-render-diagnostics --no-run >"$scratch/build.jsonl"
"${clean[@]}" KAMILLE_MIGRATION_DATABASE_URL="$owner_url" api/target/debug/kamille-migrate
# Run the real scheduler and workers on an empty clone, before any provider
# accounts are seeded. They must never pick up a fixture and call a provider.
jobs_password=$("${clean[@]}" openssl rand -hex 24)
push_password=$("${clean[@]}" openssl rand -hex 24)
"${owner[@]}" -v jobs="$jobs_password" -v push="$push_password" <<'SQL'
CREATE ROLE kamille_parity_jobs LOGIN PASSWORD :'jobs';
CREATE ROLE kamille_parity_push LOGIN PASSWORD :'push';
CREATE DATABASE kamille_parity_jobs TEMPLATE kamille_api_test;
CREATE DATABASE kamille_parity_connections TEMPLATE kamille_api_test;
SQL
for name in kamille_parity_jobs kamille_parity_connections; do
  "${psql_ci[@]}" -d "${owner_url%/*}/$name" -v jobs_role=kamille_parity_jobs -v push_role=kamille_parity_push -f api/grants/jobs.sql
done
"${clean[@]}" bun --no-env-file api/grants.ts | "${owner[@]}"
"${clean[@]}" bun --no-env-file api/writer-grants.ts | "${owner[@]}"

password=$("${clean[@]}" openssl rand -hex 24)
writer_password=$("${clean[@]}" openssl rand -hex 24)
"${owner[@]}" -v password="$password" -v writer_password="$writer_password" <<'SQL'
CREATE ROLE kamille_parity_reader LOGIN PASSWORD :'password' IN ROLE kamille_api_reader;
ALTER ROLE kamille_parity_reader SET default_transaction_read_only = on;
CREATE ROLE kamille_parity_writer LOGIN PASSWORD :'writer_password' IN ROLE kamille_api_writer;
SQL
reader_url="postgresql://kamille_parity_reader:$password@$db"
writer_url="postgresql://kamille_parity_writer:$writer_password@$db"
mark_read='public.kamille_api_mark_notifications_read(text, uuid, boolean, boolean, uuid[])'
restricted=$("${psql_ci[@]}" -d "$reader_url" -v mark_read="$mark_read" -At <<'SQL'
SELECT current_user = 'kamille_parity_reader'
   AND NOT has_function_privilege(:'mark_read', 'EXECUTE')
   AND current_setting('transaction_read_only') = 'on'
   AND has_column_privilege('public.task_labels', 'name', 'SELECT')
   AND NOT has_any_column_privilege('public.task_labels', 'INSERT,UPDATE')
   AND NOT has_table_privilege('public.task_labels', 'DELETE')
   AND NOT has_any_column_privilege('public."user"', 'SELECT')
   AND NOT has_any_column_privilege('public.session', 'SELECT')
   AND NOT has_any_column_privilege('public.integration_accounts', 'SELECT')
   AND NOT has_any_column_privilege('public.integration_credentials', 'SELECT')
   AND NOT has_any_column_privilege('public.kamille_music_cache_accounts', 'SELECT')
   AND NOT has_any_column_privilege('public.spotify_items', 'SELECT')
   AND NOT has_any_column_privilege('public.spotify_playlist_tracks', 'SELECT')
   AND NOT has_column_privilege('public.muse_connector_tokens', 'token_hash', 'SELECT')
   AND NOT has_column_privilege('public.storage_files', 'key', 'SELECT')
   AND NOT has_column_privilege('public.storage_file_variants', 'key', 'SELECT');
SQL
)
if [[ $restricted != t ]]; then
  echo "Unexpected API reader privileges." >&2
  exit 1
fi

# Check effective grants, including inherited and column-only access.
writer_restricted=$("${psql_ci[@]}" -d "$writer_url" -v mark_read="$mark_read" -At <<'SQL'
SELECT current_user = 'kamille_parity_writer'
   AND pg_has_role('kamille_api_writer', 'USAGE')
   AND current_setting('transaction_read_only') = 'off'
   AND has_schema_privilege('public', 'USAGE')
   AND has_function_privilege(:'mark_read', 'EXECUTE')
   AND NOT EXISTS (
     SELECT 1 FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
     WHERE n.nspname !~ '^pg_' AND n.nspname <> 'information_schema'
       AND c.relkind IN ('r', 'p', 'v', 'm', 'f')
       AND (has_table_privilege(c.oid, 'SELECT,INSERT,UPDATE,DELETE,TRUNCATE,REFERENCES,TRIGGER')
            OR has_any_column_privilege(c.oid, 'SELECT,INSERT,UPDATE,REFERENCES'))
   );
SQL
)
if [[ $writer_restricted != t ]]; then
  echo "Unexpected API writer privileges." >&2
  exit 1
fi

# Frozen Better Auth hash for the synthetic password Café parity 42.
auth_password=$("${clean[@]}" openssl rand -hex 24)
auth_hash=a74b7ebda0fa6f9ec6a6fd8409189144:5e592c062cd1a5cc1462887682ad5a123e77f0786833311b094b07dbb9a3b260ee026170fdbda147cccd73fda890ad2ac342c5601de1874afad17c3e7920800f
"${owner[@]}" -v password="$auth_password" -v hash="$auth_hash" -f api/parity/native-auth.sql
# After the functions of sign-in, and before any fixture adds functions of its own.
"${owner[@]}" -q -v retired="$(<api/retired.json)" -f api/parity/retired.sql
"${owner[@]}" -v hash="$auth_hash" -f api/parity/direct-todoist.sql
"${owner[@]}" -f api/parity/task-thread.sql
"${owner[@]}" -f api/parity/task-repeat.sql
"${owner[@]}" -f api/parity/task-actions.sql
"${owner[@]}" -f api/parity/account-erasure.sql
"${owner[@]}" -f api/parity/direct-media.sql
"${owner[@]}" -f api/server/tests/direct/task_limits.sql
"${owner[@]}" -f api/server/tests/direct/sharing.sql
"${owner[@]}" -f api/server/tests/direct/music.sql
for file in api/server/tests/direct/*_answers.sql; do
  "${owner[@]}" -f "$file"
done
"${owner[@]}" -f api/server/tests/direct/notices.sql
"${owner[@]}" -f api/server/tests/direct/filters.sql
"${owner[@]}" -f api/server/tests/direct/food_limits.sql
"${owner[@]}" -f api/server/tests/direct/food_servers.sql
"${owner[@]}" -f api/server/tests/direct/paused.sql
"${owner[@]}" -f api/server/tests/direct/unusual.sql
"${owner[@]}" -v hash="$auth_hash" -f api/server/tests/direct/reads.sql
"${owner[@]}" <<'SQL'
INSERT INTO integration_providers(slug,display_name,category,auth_type,created_at,updated_at)
VALUES ('hardcover','Hardcover','books','oauth',now(),now()) ON CONFLICT (slug) DO NOTHING;
INSERT INTO integration_accounts(user_id,provider_slug,status,created_at,updated_at)
VALUES ('auth-parity','hardcover','connected',now(),now());
INSERT INTO oauth_clients(id,name,redirect_uris,token_endpoint_auth_method,created_at)
 VALUES('direct-fixture','Example “Client”','["https://client.example.test/return?app=yes","http://127.0.0.1/return"]','none',now());
INSERT INTO account_feature_flags(user_id,flag,enabled_at) SELECT id,'bowel_movement_tracking',now() FROM "user"
  WHERE id IN ('auth-parity','health-full','health-friend','health-stranger','health-ended');
INSERT INTO storage_files(id,user_id,bucket,region,key,folder,filename,content_type,is_public,source,status,s3_uri,http_url,created_at,updated_at)
SELECT ('40000000-0000-4000-8000-00000000000'||i)::uuid,CASE WHEN i=2 THEN 'auth-provider' ELSE 'auth-parity' END,
       'images','auto','users/sample/profile/'||i||'.jpg','profile',i||'.jpg','image/jpeg',i=3,
       'test',CASE WHEN i=4 THEN 'pending' ELSE 'ready' END,'s3://images/'||i,'https://unused.example/'||i,now(),now()
FROM generate_series(1,4) i;
INSERT INTO task_labels(user_id,name,created_at,updated_at) VALUES
  ('auth-parity','Owned',now(),now()), ('auth-provider','Other',now(),now());
INSERT INTO task_projects(id,user_id,name,created_at,updated_at) VALUES
  ('10000000-0000-4000-8000-000000000001','auth-parity','House',now(),now()),
  ('10000000-0000-4000-8000-000000000002','auth-provider','Other',now(),now());
INSERT INTO task_sections(id,user_id,project_id,name,created_at,updated_at)
SELECT ('20000000'||substr(id::text,9))::uuid,user_id,id,'Section',now(),now()
  FROM task_projects WHERE user_id IN ('auth-parity','auth-provider');
INSERT INTO tasks(id,user_id,project_id,section_id,content,labels,due_date,created_at,updated_at)
SELECT ('30000000'||substr(id::text,9))::uuid,user_id,project_id,id,
       'Water plants',ARRAY['garden'],'2026-05-10',now(),now()
  FROM task_sections WHERE user_id IN ('auth-parity','auth-provider');
INSERT INTO public."user"(id,name,email,account_type,created_at,updated_at)
VALUES ('fixture-sole-admin','Sole Admin','sole-admin@example.test','admin',now(),now());
INSERT INTO task_changes(user_id,revision) VALUES ('auth-parity', 7);
INSERT INTO public.account(id,user_id,account_id,provider_id,password,created_at,updated_at)
SELECT 'fixture-sole-admin','fixture-sole-admin','fixture-sole-admin','credential',password,now(),now()
FROM public.account WHERE id='auth-parity';
SQL
test_binary() {
  "${clean[@]}" bun --no-env-file -e '
    const rows = (await Bun.stdin.text()).trim().split("\n").map(line => JSON.parse(line));
    const matches = rows.filter(r => r.reason === "compiler-artifact" &&
      r.profile.test && r.executable && r.target.name === process.argv[1]);
    if (matches.length !== 1) throw Error("Missing or ambiguous test executable");
    console.log(matches[0].executable);
  ' "$1" <"$scratch/build.jsonl"
}
public_test=$(test_binary public_api)
identity_test=$(test_binary native_auth)
connections_test=$(test_binary connections)
library_test=$(test_binary kamille_api)
parser_test=$(test_binary kamille-api)
# A concurrent default build can replace the feature-enabled binary during auth tests.
api=$scratch/kamille-api
cp api/target/debug/kamille-api "$api"
[[ -z ${TEST_CLOCK:-} ]] || { cp "$api" "$TEST_CLOCK/real-api"; api=$TEST_CLOCK/api; }
# An empty libtest filter exits successfully. Fail if feature or test changes
# would otherwise quietly remove an integration suite from CI.
require_test() {
  "${clean[@]}" "$1" --ignored --list | grep -Fx "$2: test" >/dev/null ||
    { echo "Missing fixture test: $2" >&2; exit 1; }
}
require_test "$public_test" without_gateway
for name in tasks food_and_workouts people media week reads; do
  require_test "$public_test" "busy_$name"
done
require_test "$public_test" direct_reads::every_get_route_answers
require_test "$public_test" direct_unusual::unusual_data_has_an_answer
require_test "$identity_test" existing_credentials
require_test "$connections_test" a_sync_is_one_job
require_test "$connections_test" a_sync_says_when_spotify_wants_a_wait
require_test "$connections_test" a_busy_database_after_a_sync_or_refresh_asks_for_no_other
require_test "$connections_test" a_disconnect_removes_what_is_promised
require_test "$connections_test" workouts_go_to_hevy_as_soon_as_the_person_wants_it
require_test "$connections_test" books::hardcover_finds_and_adds_books
require_test "$connections_test" callbacks::a_connection_is_made_once
require_test "$connections_test" uploads::a_picture_from_the_phone_is_shown
require_test "$connections_test" films::a_search_shows_what_tmdb_finds
require_test "$connections_test" films::tmdb_is_asked_for_what_is_not_here
require_test "$connections_test" exercises::the_list_does_not_wait_for_links
require_test "$library_test" identity::erasure::tests::erasure_survives_disconnect
require_test "$library_test" identity::email::integration::inbox_proofs_and_recovery
require_test "$library_test" identity::email::integration::new_devices_are_announced
require_test "$library_test" identity::password::integration::sign_ins_wait_for_a_slot
require_test "$library_test" identity::password::integration::only_checked_passwords_count
require_test "$library_test" identity::password::integration::a_try_counts_before_its_hash_starts
require_test "$library_test" identity::password::integration::sessions_and_proofs_use_the_kept_slot
require_test "$library_test" identity::password::integration::a_link_or_proof_allows_a_few_passwords
require_test "$library_test" identity::password::integration::ipv6_sites_have_their_own_window
require_test "$library_test" identity::password::integration::known_sign_ins_share_the_kept_slot
require_test "$parser_test" public::media::imports::csv::tests::library_csv_matches_spa
require_test "$parser_test" public::media::imports::letterboxd::tests::letterboxd_matches_spa
require_test "$parser_test" public::app_tasks::quick::quick_add_preview_matches_spa
require_test "$parser_test" public::app_tasks::quick::repeat::recurrence_matches_spa
scripts/ran-tests.sh "${clean[@]}" "$parser_test" --ignored matches_spa
# Each feature with stored answers has a test that compares them.
for file in api/server/tests/direct/*_answers.*; do
  name=$(basename "${file%_answers.*}")
  require_test "$public_test" "direct_answers::$name::answers_stay_the_same"
done
# The ignored tests of every crate beside the server. Those of the library in a module
# `database` run here, before the API changes a row of the fixtures. Any other one has to
# be in the queue rehearsal, and one of the folder `tests` with `--test FILE`. The names
# come from the built tests, and their number has to be the one in the source. So no
# crate can have a test that nothing runs.
crate_tests() {
  "${clean[@]}" bun --no-env-file -e '
    const rows = (await Bun.stdin.text()).trim().split("\n").map(line => JSON.parse(line));
    for (const r of rows)
      if (r.reason === "compiler-artifact" && r.profile.test && r.executable &&
        r.target.src_path.includes(`/api/crates/${process.argv[1]}/tests/`))
        console.log(r.target.name, r.executable);
  ' "$1" <"$scratch/build.jsonl"
}
ignored_tests() { "${clean[@]}" "$1" --ignored --list | sed -n 's/: test$//p'; }
marked() { { grep -rE '^[[:space:]]*#\[ignore' "$1" --include='*.rs' 2>/dev/null || true; } | wc -l; }
# Each command of the rehearsal in one line, without those that are commented out.
rehearsal=$(awk '/^[[:space:]]*#/ { next } sub(/\\$/, "") { printf "%s", $0; next } { print }' scripts/queue-maintenance.sh)
rehearsed() { grep -qE "^[^#]*scripts/fixture-test\.sh kamille-$1( |\$)" <<<"$rehearsal"; }
for folder in api/crates/*/; do
  [[ -z $answers$connections ]] || break
  crate=$(basename "$folder")
  feature_test=$(test_binary "kamille_$crate")
  ignored=$(ignored_tests "$feature_test")
  if (( $(grep -c . <<<"$ignored") != $(marked "${folder}src") )); then
    echo "kamille-$crate marks another number of tests with #[ignore] than its library has: $ignored" >&2
    exit 1
  fi
  for name in $ignored; do
    [[ ::$name == *::database::* ]] || rehearsed "$crate ${name##*::}" ||
      { echo "No script runs $name of kamille-$crate. Move it into a module named database." >&2; exit 1; }
  done
  outside=0
  while read -r file binary; do
    for name in $(ignored_tests "$binary"); do
      outside=$((outside + 1))
      rehearsed "$crate $name( .*)? --test $file" ||
        { echo "No script runs $name in tests/$file.rs of kamille-$crate." >&2; exit 1; }
    done
  done < <(crate_tests "$crate")
  if (( outside != $(marked "${folder}tests") )); then
    echo "kamille-$crate marks another number of tests with #[ignore] in tests/ than were built: $outside" >&2
    exit 1
  fi
  [[ $'\n'$ignored == *[$'\n':]database::* ]] || continue
  for prepared in on off; do
    scripts/ran-tests.sh "${clean[@]}" READER_PARITY_DB_PASSWORD="$password" \
      DATABASE_PREPARED_STATEMENTS=$prepared "$feature_test" --ignored database::
  done
done
"${clean[@]}" bun --no-env-file api/parity/connector-schema.ts
# Redis is private to this invocation. Never use a caller-supplied server.
redis_password=$("${clean[@]}" openssl rand -hex 24)
redis_port=$(free_port)
printf 'requirepass %s\ndatabases 64\n' "$redis_password" >"$scratch/redis.conf"
"${clean[@]}" redis-server "$scratch/redis.conf" --bind 127.0.0.1 --port "$redis_port" \
  --dir "$scratch" --save '' --appendonly no >"$scratch/redis.log" 2>&1 &
redis_pid=$!
redis_answers() {
  [[ $("${clean[@]}" REDISCLI_AUTH="$redis_password" redis-cli -h 127.0.0.1 -p "$redis_port" PING 2>/dev/null) == PONG ]]
}
wait_ready Redis "$redis_pid" "$scratch/redis.log" redis_answers
fixture_password=$("${clean[@]}" openssl rand -hex 24)
"${owner[@]}" -v fixture="$fixture_password" <<'SQL'
CREATE ROLE kamille_parity_fixture LOGIN PASSWORD :'fixture';
GRANT EXECUTE ON FUNCTION public.kamille_worker_hevy_claim_link(),
 public.kamille_worker_summary_request(uuid,jsonb) TO kamille_parity_fixture;
GRANT SELECT(id,claimed,cipher,nonce,outcome), UPDATE(outcome) ON public.kamille_api_provider_jobs TO kamille_parity_fixture;
-- For direct/connections_answers.rs, which plays the workers and the operator.
GRANT SELECT(user_id,provider,operation) ON public.kamille_api_provider_jobs TO kamille_parity_fixture;
GRANT SELECT, DELETE ON public.kamille_api_sync_jobs TO kamille_parity_fixture;
GRANT SELECT(id,user_id,provider_slug), UPDATE(status) ON public.integration_accounts TO kamille_parity_fixture;
GRANT SELECT(account_id,status,started_at), INSERT, UPDATE(status,error,finished_at,updated_at) ON public.integration_sync_runs TO kamille_parity_fixture;
GRANT SELECT(slug), UPDATE(enabled,deleted_at) ON public.integration_providers TO kamille_parity_fixture;
SQL
# The tests over HTTP. Each one that is not listed here has a program, a copy of the databases
# and a number of Redis of its own, so that it can run beside others. These two stay in the
# first database: both need the runner, and the checks below look at what they leave.
first=(without_gateway direct_answers::connections::answers_stay_the_same)
[[ -z $answers ]] || first=("direct_answers::$answers::answers_stay_the_same")
# The ones that wait the longest come first, and then the others fill the gaps.
copied=$(ignored_tests "$public_test" | grep -vFx "$(printf '%s\n' "${first[@]}")" | sort)
copied="$(grep '^busy_' <<<"$copied") $(grep -v '^busy_' <<<"$copied")"
"${owner[@]}" -q -c 'CREATE DATABASE kamille_parity_fresh TEMPLATE kamille_api_test' \
  -c 'CREATE DATABASE kamille_parity_fresh_jobs TEMPLATE kamille_parity_jobs'
mkdir "$scratch/beside"
http_tests() {
  local copy=$1
  shift
  new_port
  beside "$scratch/beside" "$1" scripts/ran-tests.sh "${clean[@]}" ${copy:+"PARITY_COPY=$copy"} \
    AUTH_PARITY_DB_PASSWORD="$auth_password" FIXTURE_PARITY_DB_PASSWORD="$fixture_password" \
    READER_PARITY_DB_PASSWORD="$password" WRITER_PARITY_DB_PASSWORD="$writer_password" \
    JOBS_PARITY_DB_PASSWORD="$jobs_password" PUSH_PARITY_DB_PASSWORD="$push_password" \
    PARITY_REDIS_PORT="$redis_port" PARITY_REDIS_PASSWORD="$redis_password" \
    PARITY_API_PORT="$port" PARITY_API_BINARY="$api" ${TEST_CLOCK:+"$TEST_CLOCK/test"} \
    "$public_test" --ignored --test-threads=1 --exact "$@"
}
"${clean[@]}" FIXTURE_PARITY_DB_PASSWORD="$fixture_password" bun --no-env-file api/parity/direct-runner.ts "$scratch/done" &
runner=$!
[[ -n $connections ]] || http_tests '' "${first[@]}"
if [[ -n $answers ]]; then beside_passed; finished; exit 0; fi
# The connected services, with a stand-in for each, in a database without other fixtures.
connections_url="${owner_url%/*}/kamille_parity_connections"
for grants in api/grants.ts api/writer-grants.ts; do
  "${clean[@]}" bun --no-env-file "$grants" | "${psql_ci[@]}" -d "$connections_url"
done
"${psql_ci[@]}" -d "$connections_url" -f api/grants/auth.sql
beside "$scratch/beside" connections scripts/ran-tests.sh "${clean[@]}" CONNECTIONS_OWNER_URL="$connections_url" \
  AUTH_PARITY_DB_PASSWORD="$auth_password" READER_PARITY_DB_PASSWORD="$password" \
  WRITER_PARITY_DB_PASSWORD="$writer_password" JOBS_PARITY_DB_PASSWORD="$jobs_password" \
  PUSH_PARITY_DB_PASSWORD="$push_password" PARITY_REDIS_PORT="$redis_port" \
  PARITY_REDIS_PASSWORD="$redis_password" PARITY_API_BINARY="$api" \
  ${TEST_CLOCK:+"$TEST_CLOCK/test"} "$connections_test" --ignored --test-threads=1 \
  ${connections:+"$connections::"}
if [[ -n $connections ]]; then beside_passed; finished; exit 0; fi
# The tests of the connections use number 3 of Redis.
copy=10
for name in $copied; do
  "${owner[@]}" -q -c "CREATE DATABASE kamille_api_test_$copy TEMPLATE kamille_parity_fresh" \
    -c "CREATE DATABASE kamille_parity_jobs_$copy TEMPLATE kamille_parity_fresh_jobs"
  http_tests "$copy" "$name"
  [[ $name != direct_answers::social::* ]] || social_copy=$copy
  copy=$((copy + 1))
done
beside_passed
touch "$scratch/done"
wait "$runner"
runner=
# The synthetic consumer has stopped. The unlink should time out locally.
"${owner[@]}" <<'SQL'
SET timezone='UTC';
INSERT INTO public."user"(id,name,email,email_verified,created_at,updated_at)
 VALUES ('closing-account','Closing','closing@example.test',false,now(),now());
INSERT INTO public.session(id,user_id,token,expires_at,created_at,updated_at)
 VALUES ('closing-session','closing-account','eraseTemporaryAccount',now()+interval '1 hour',now(),now());
INSERT INTO public.integration_accounts(id,user_id,provider_slug,status,created_at,updated_at)
 VALUES(gen_random_uuid(),'closing-account','todoist','connected',now(),now());
SQL
scripts/ran-tests.sh "${clean[@]}" AUTH_PARITY_DB_PASSWORD="$auth_password" \
  "$library_test" --ignored erasure_survives_disconnect
"${owner[@]}" -f api/server/tests/direct/erased.sql

# What no test may leave, in the database of each. direct/sharing.sql gives some of it to the
# accounts `leaving-…`, which are deleted in the first database only.
for name in kamille_api_test $(seq -f 'kamille_api_test_%g' 10 $((copy - 1))); do
  "${psql_ci[@]}" -q -d "${owner_url%/*}/$name" <<'SQL'
DO $nothing$
BEGIN
  IF EXISTS (SELECT FROM public.kamille_api_operations) OR EXISTS (SELECT FROM public.kamille_api_task_jobs
    WHERE user_id NOT LIKE 'leaving-%' OR current_database()='kamille_api_test') THEN
    RAISE EXCEPTION 'Standalone listener requested a legacy operation in %', current_database();
  END IF;
  IF EXISTS (SELECT FROM kamille_api_effects WHERE user_id='auth-provider')
    OR EXISTS (SELECT FROM task_projects WHERE user_id='auth-provider' AND is_inbox)
    OR EXISTS (SELECT FROM user_preferences WHERE user_id='auth-provider')
    OR NOT EXISTS (SELECT FROM notifications WHERE user_id='auth-provider' AND kind='syncFailures' AND read_at IS NULL) THEN
    RAISE EXCEPTION 'A request of someone else changed auth-provider in %', current_database();
  END IF;
  IF EXISTS (SELECT FROM kamille_api_notice_pages
    WHERE user_id NOT LIKE 'leaving-%' OR current_database()='kamille_api_test') THEN
    RAISE EXCEPTION 'Pages of notifications are left in %', current_database();
  END IF;
  IF EXISTS (SELECT FROM task_projects WHERE is_inbox AND deleted_at IS NULL GROUP BY user_id HAVING count(*)>1) THEN
    RAISE EXCEPTION 'An account has two Inboxes in %', current_database();
  END IF;
END $nothing$;
SQL
done
# The account that direct/social_answers.rs deletes in the app.
[[ $("${psql_ci[@]}" -At -d "${owner_url%/*}/kamille_api_test_$social_copy" \
  -c "SELECT count(*) FROM kamille_auth.erasures WHERE outcome='deleted'") == 1 ]] ||
  { echo "The account of the social answers was not deleted." >&2; exit 1; }
"${owner[@]}" <<'SQL'
DELETE FROM public."user" WHERE id='fixture-sole-admin';
DO $check$
BEGIN
  IF (SELECT scopes FROM public.oauth_authorization_codes WHERE client_id='direct-fixture'
        AND user_id='auth-parity' AND redirect_uri='http://127.0.0.1:45111/return') IS DISTINCT FROM 'read' THEN
    RAISE EXCEPTION 'Consent lost the return address or expanded requested scopes';
  END IF;
  IF (SELECT count(*) FROM kamille_api_effects WHERE user_id='auth-linked' AND action IN ('todoist-open','todoist-push')) <> 2
     OR (SELECT local_version FROM todoist_links WHERE user_id='auth-linked' AND remote_id='remote-1') IS DISTINCT FROM 1 THEN
    RAISE EXCEPTION 'Linked task edit lost provider effects or overwrote the sync baseline';
  END IF;
  IF (SELECT count(*) FROM kamille_api_effects WHERE user_id='auth-parity' AND action='badge') <> 1 THEN
    RAISE EXCEPTION 'Direct notification effects were not coalesced by account';
  END IF;
  IF (SELECT count(*) FROM task_projects WHERE user_id='auth-parity' AND is_inbox) <> 1
     OR (SELECT count(*) FROM task_sync_log l JOIN task_projects p ON p.id::text=l.key AND p.user_id=l.user_id
          WHERE l.kind='project' AND p.user_id='auth-parity' AND p.is_inbox) <> 1 THEN
    RAISE EXCEPTION 'First-use Inbox creation did not commit exactly one project';
  END IF;
  IF NOT EXISTS (SELECT 1 FROM user_preferences WHERE user_id='auth-parity' AND fitness_rest_seconds=91
                 AND preferences #>> '{notifications,summaries,weekly}' = 'false') THEN
    RAISE EXCEPTION 'A replay changed the preferences';
  END IF;
END $check$;
SQL
"${owner[@]}" -f api/parity/direct-effects.sql
auth_secret=$("${clean[@]}" openssl rand -hex 32)
auth_test=("${clean[@]}" AUTH_PARITY_DB_PASSWORD="$auth_password" AUTH_PARITY_SECRET="$auth_secret")
scripts/ran-tests.sh "${auth_test[@]}" "$library_test" --ignored identity::email::integration
scripts/ran-tests.sh "${auth_test[@]}" "$library_test" --ignored identity::password::integration
scripts/ran-tests.sh "${auth_test[@]}" "$identity_test" --ignored

if [[ ${1:-} == --direct-only ]]; then
  finished
  exit 0
fi

# Exercise live readiness on the public router. The workers run beside it, in a database of
# their own without any account.
port=$(free_port)
base="http://127.0.0.1:$port"
server_ready() {
  [[ $("${clean[@]}" curl -q -s --max-time 1 -o /dev/null -w '%{http_code}' "$base/readyz") == 200 ]]
}
workers="127.0.0.1:$postgres_port/kamille_parity_jobs"
# This one has all settings of a complete installation of an older version, with push and
# pictures on. The eight in `old` do nothing any more.
old=(KAMILLE_STANDALONE)
for name in JOBS BOOK_IMPORTS LETTERBOXD TODOIST HARDCOVER HEVY_EXPORT GITHUB_SYNC; do
  old+=("KAMILLE_RUST_$name")
done
push_key=$("${clean[@]}" openssl genpkey -algorithm EC \
  -pkeyopt ec_paramgen_curve:P-256 -pkeyopt ec_param_enc:named_curve)
"${clean[@]}" "${old[@]/%/=1}" KAMILLE_RUST_PUSH=1 KAMILLE_RUST_PICTURES=1 \
  APNS_TEAM_ID=ABCDE12345 APNS_KEY_ID=ABCDE12345 APNS_BUNDLE_ID=app.test \
  APNS_KEY="$push_key" PORT="$port" DATABASE_URL="$reader_url" \
  BETTER_AUTH_SECRET="$auth_secret" KAMILLE_AUTH_DATABASE_URL="postgresql://kamille_parity_auth:$auth_password@$db" \
  KAMILLE_API_WRITE_DATABASE_URL="$writer_url" KAMILLE_API_BIND=127.0.0.1 EMAIL_DELIVERY=off \
  KAMILLE_JOBS_DATABASE_URL="postgresql://kamille_parity_jobs:$jobs_password@$workers" \
  KAMILLE_PUSH_DATABASE_URL="postgresql://kamille_parity_push:$push_password@$workers" \
  REDIS_URL="redis://:$redis_password@127.0.0.1:$redis_port/4" \
  S3_BUCKET=images S3_REGION=auto S3_ENDPOINT=https://storage.example.test S3_ACCESS_KEY_ID=synthetic S3_SECRET_ACCESS_KEY=synthetic \
  INTEGRATIONS_KMS_KEY=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA= \
  HTTP_PROXY=http://127.0.0.1:1 HTTPS_PROXY=http://127.0.0.1:1 NO_PROXY=127.0.0.1 \
  "$scratch/kamille-api" >"$scratch/rust.log" 2>&1 &
rust_pid=$!
wait_ready "The API" "$rust_pid" "$scratch/rust.log" server_ready
# It runs every worker, and says once which settings do nothing.
plain=$(sed $'s/\033\\[[0-9;]*m//g' "$scratch/rust.log")
[[ $plain == *'background workers registered checks=27 push=true pictures=true'* ]] ||
  { echo "Some workers of a complete installation do not run: $plain" >&2; exit 1; }
for name in "${old[@]}"; do
  [[ $(grep -cw "$name" <<<"$plain") == 1 ]] || { echo "The log does not name $name once." >&2; exit 1; }
done
# Ask this rehearsal build for a new check, since /readyz shares its answer
# between callers for two seconds. A normal build ignores the query.
assert_ready() {
  local actual
  actual=$("${clean[@]}" curl -q -sS --max-time 3 -o /dev/null -w '%{http_code}' "$base/readyz?fresh")
  [[ $actual == "$1" ]] || { echo "Readiness at line ${BASH_LINENO[0]} returned $actual, expected $1" >&2; exit 1; }
}
# An absent direct Inbox function or missing privilege must fail closed.
"${owner[@]}" -c 'REVOKE EXECUTE ON FUNCTION public.kamille_api_ensure_inbox(text,uuid) FROM kamille_api_writer'
assert_ready 503
"${owner[@]}" -c 'ALTER FUNCTION public.kamille_api_ensure_inbox(text,uuid) RENAME TO parity_pending_inbox'
assert_ready 503
"${owner[@]}" -c 'ALTER FUNCTION public.parity_pending_inbox(text,uuid) RENAME TO kamille_api_ensure_inbox'
"${owner[@]}" -c 'GRANT EXECUTE ON FUNCTION public.kamille_api_ensure_inbox(text,uuid) TO kamille_api_writer'
assert_ready 200
# A dropped grant after startup must take the service out of rotation.
"${owner[@]}" -c 'REVOKE SELECT (name) ON public.task_labels FROM kamille_api_reader'
assert_ready 503
"${clean[@]}" bun --no-env-file api/grants.ts | "${owner[@]}"
assert_ready 200
# What api/retired.json names can be gone, but not another column of the same view.
"${owner[@]}" -c 'ALTER VIEW public.kamille_api_mobile_whoop RENAME COLUMN needs_bun TO parity_gone' \
  -c 'ALTER TABLE public.kamille_api_effect_pulse RENAME TO parity_pulse'
assert_ready 200
"${owner[@]}" -c 'ALTER VIEW public.kamille_api_mobile_whoop RENAME COLUMN status TO parity_status'
assert_ready 503
"${owner[@]}" -c 'ALTER VIEW public.kamille_api_mobile_whoop RENAME COLUMN parity_status TO status' \
  -c 'ALTER VIEW public.kamille_api_mobile_whoop RENAME COLUMN parity_gone TO needs_bun' \
  -c 'ALTER TABLE public.parity_pulse RENAME TO kamille_api_effect_pulse'
assert_ready 200
# The narrow connection view never requires direct integration account access.
"${owner[@]}" -c 'GRANT SELECT (user_id) ON public.integration_accounts TO kamille_api_reader'
assert_ready 503
"${owner[@]}" -c 'REVOKE SELECT (user_id) ON public.integration_accounts FROM kamille_api_reader'
assert_ready 200
# Recipe display data comes through a view, never a direct auth-table grant.
"${owner[@]}" -c 'GRANT SELECT (name) ON public."user" TO kamille_api_reader'
assert_ready 503
"${owner[@]}" -c 'REVOKE SELECT (name) ON public."user" FROM kamille_api_reader'
assert_ready 200
# NOINHERIT still lets the reader SET ROLE. The reader login itself must
# never be a member of the writer group, even temporarily.
"${owner[@]}" -c 'GRANT kamille_api_writer TO kamille_parity_reader WITH INHERIT FALSE'
assert_ready 503
"${owner[@]}" -c 'REVOKE kamille_api_writer FROM kamille_parity_reader'
assert_ready 200
"${owner[@]}" -c 'GRANT SELECT (id) ON public.notifications TO kamille_parity_writer'
assert_ready 503
"${owner[@]}" -c 'REVOKE SELECT (id) ON public.notifications FROM kamille_parity_writer'
assert_ready 200
# The writer needs every wrapper, but may never call internal claim helpers.
"${owner[@]}" -c 'REVOKE EXECUTE ON FUNCTION public.kamille_api_clear_weather(text,uuid,uuid,text) FROM kamille_api_writer'
assert_ready 503
"${clean[@]}" bun --no-env-file api/writer-grants.ts | "${owner[@]}"
assert_ready 200
"${owner[@]}" -c 'GRANT EXECUTE ON FUNCTION public.kamille_api_claim_web(text,uuid) TO kamille_api_writer'
assert_ready 503
"${owner[@]}" -c 'REVOKE EXECUTE ON FUNCTION public.kamille_api_claim_web(text,uuid) FROM kamille_api_writer'
assert_ready 200
# Restricted views must not be accompanied by direct access to their sources.
for table in account account_feature_flags oauth_grants oauth_clients oauth_authorization_codes integration_sync_runs spotify_items spotify_plays spotify_list_entries push_devices activity_comments profile_pictures; do
  "${owner[@]}" -c "GRANT SELECT ON public.$table TO kamille_api_reader"
  assert_ready 503
  "${owner[@]}" -c "REVOKE SELECT ON public.$table FROM kamille_api_reader"
  assert_ready 200
done

# The PG16 service is disposable. Never query the statistics themselves.
# Both provisioning and running replicas must reject unsafe privileges.
check_writer_rejected() {
  if "${clean[@]}" bun --no-env-file api/writer-grants.ts | "${owner[@]}" >/dev/null 2>&1; then
    echo "Writer provisioning accepted an unsafe privilege." >&2
    exit 1
  fi
  assert_ready 503
}
check_writer_ready() {
  "${clean[@]}" bun --no-env-file api/writer-grants.ts | "${owner[@]}"
  assert_ready 200
}
"${owner[@]}" -c 'CREATE VIEW public.pg_stat_statements AS SELECT 1 AS sample; GRANT SELECT ON public.pg_stat_statements TO PUBLIC'
check_writer_rejected
"${owner[@]}" -c 'DROP VIEW public.pg_stat_statements; CREATE EXTENSION pg_stat_statements WITH SCHEMA public'
check_writer_ready
"${owner[@]}" -c 'GRANT SELECT ON public.pg_stat_statements TO kamille_parity_writer'
check_writer_rejected
"${owner[@]}" -c 'REVOKE SELECT ON public.pg_stat_statements FROM kamille_parity_writer'
check_writer_ready
"${owner[@]}" -c 'GRANT SELECT (dealloc) ON public.pg_stat_statements_info TO kamille_api_writer'
check_writer_rejected
"${owner[@]}" -c 'REVOKE SELECT (dealloc) ON public.pg_stat_statements_info FROM kamille_api_writer'
check_writer_ready
"${owner[@]}" -c 'GRANT pg_read_all_stats TO kamille_parity_writer WITH INHERIT FALSE'
check_writer_rejected
"${owner[@]}" -c 'REVOKE pg_read_all_stats FROM kamille_parity_writer'
check_writer_ready

# A deploy grants the next version's functions while this version still serves.
# Provisioning by this version keeps the exact set, readiness accepts the extra.
next='public.kamille_api_parity_next(text,uuid)'
create_next() {
  "${owner[@]}" -c "CREATE FUNCTION $next RETURNS jsonb LANGUAGE sql SECURITY DEFINER
      SET search_path=pg_catalog,pg_temp AS 'SELECT NULL::jsonb'" \
    -c "REVOKE ALL ON FUNCTION $next FROM PUBLIC" -c "GRANT EXECUTE ON FUNCTION $next TO kamille_api_writer"
}
create_next
if "${clean[@]}" bun --no-env-file api/writer-grants.ts | "${owner[@]}" >"$scratch/extra" 2>&1; then
  echo "Writer provisioning accepted an unknown function." >&2
  exit 1
fi
grep -q 'Unexpected writer function privileges' "$scratch/extra"
assert_ready 200
# An extra function must have the owner, search path and ACL of a writer function.
for unsafe in "GRANT EXECUTE ON FUNCTION $next TO PUBLIC" \
  "GRANT EXECUTE ON FUNCTION $next TO kamille_api_reader" \
  "GRANT EXECUTE ON FUNCTION $next TO kamille_parity_writer" \
  "GRANT EXECUTE ON FUNCTION $next TO kamille_api_writer WITH GRANT OPTION" \
  "ALTER FUNCTION $next SECURITY INVOKER" \
  "ALTER FUNCTION $next RESET search_path" \
  "ALTER FUNCTION $next OWNER TO kamille_parity_fixture" \
  "ALTER FUNCTION $next RENAME TO parity_next"; do
  "${owner[@]}" -c "$unsafe"
  assert_ready 503
  "${owner[@]}" -c "DROP FUNCTION IF EXISTS $next, public.parity_next(text,uuid)"
  assert_ready 200
  create_next
  assert_ready 200
done
"${owner[@]}" -c "DROP FUNCTION $next"
# Extra functions never replace a missing one, even as an overload or with
# the right arguments and another result.
inbox='public.kamille_api_ensure_inbox(text,uuid)'
"${owner[@]}" -c "ALTER FUNCTION $inbox RENAME TO kamille_api_parity_next"
assert_ready 503
for replacement in 'public.kamille_api_ensure_inbox(text,uuid,text)' "$inbox"; do
  "${owner[@]}" -c "CREATE FUNCTION $replacement RETURNS jsonb LANGUAGE sql SECURITY DEFINER
      SET search_path=pg_catalog,pg_temp AS 'SELECT NULL::jsonb'" \
    -c "REVOKE ALL ON FUNCTION $replacement FROM PUBLIC" \
    -c "GRANT EXECUTE ON FUNCTION $replacement TO kamille_api_writer"
  assert_ready 503
  "${owner[@]}" -c "DROP FUNCTION $replacement"
done
"${owner[@]}" -c "ALTER FUNCTION $next RENAME TO kamille_api_ensure_inbox"
check_writer_ready

# A same-name nonunique index cannot provide ON CONFLICT arbitration.
"${owner[@]}" -c 'DROP INDEX public.nutrition_water_logs_request_unique; CREATE INDEX nutrition_water_logs_request_unique ON public.nutrition_water_logs(user_id, client_request_id) WHERE client_request_id IS NOT NULL'
check_writer_rejected
"${owner[@]}" -c 'DROP INDEX public.nutrition_water_logs_request_unique; CREATE UNIQUE INDEX nutrition_water_logs_request_unique ON public.nutrition_water_logs(user_id, client_request_id) WHERE client_request_id IS NOT NULL'
check_writer_ready

"${owner[@]}" -c 'DROP INDEX public.task_view_options_user_view_idx; CREATE INDEX task_view_options_user_view_idx ON public.task_view_options(user_id, view_key)'
check_writer_rejected
"${owner[@]}" -c 'DROP INDEX public.task_view_options_user_view_idx; CREATE UNIQUE INDEX task_view_options_user_view_idx ON public.task_view_options(user_id, view_key)'
check_writer_ready
"${owner[@]}" -c 'REVOKE EXECUTE ON FUNCTION public.kamille_api_write_entry(text,uuid,text,uuid,uuid,text) FROM kamille_api_writer'
assert_ready 503
check_writer_ready
for table in task_sections tasks; do
  "${owner[@]}" -c "ALTER TABLE public.$table DISABLE TRIGGER task_sync_log_insert"
  assert_ready 503
  "${owner[@]}" -c "ALTER TABLE public.$table ENABLE TRIGGER task_sync_log_insert"
  check_writer_ready
done

# A committed edit without its sync row would leave other devices stale.
for table in task_labels task_filters task_projects task_sections tasks; do
  "${owner[@]}" -c "ALTER TABLE public.$table DISABLE TRIGGER task_sync_log_update"
  assert_ready 503
  "${owner[@]}" -c "ALTER TABLE public.$table ENABLE TRIGGER task_sync_log_update"
  assert_ready 200
done

# Parent row locks only serialize child creation when FK checks run.
for table in fitness_progress_photos todoist_links integration_accounts; do
  "${owner[@]}" -c "ALTER TABLE public.$table DISABLE TRIGGER ALL"
  assert_ready 503
  "${owner[@]}" -c "ALTER TABLE public.$table ENABLE TRIGGER ALL"
  assert_ready 200
done

# The shared answer that everyone else reads must follow within a few seconds.
settles() {
  local actual= deadline=$((SECONDS + 6))
  while ((SECONDS < deadline)); do
    actual=$("${clean[@]}" curl -q -sS --max-time 4 -o /dev/null -w '%{http_code}' "$base/readyz")
    [[ $actual == "$1" ]] && return 0
    sleep .2
  done
  echo "Shared readiness at line ${BASH_LINENO[0]} stayed $actual, expected $1" >&2
  exit 1
}
for right in 'SELECT (name) ON public.task_labels|kamille_api_reader' \
  'EXECUTE ON FUNCTION public.kamille_api_ensure_inbox(text,uuid)|kamille_api_writer' \
  'EXECUTE ON FUNCTION kamille_auth.lookup(text)|kamille_auth_service'; do
  "${owner[@]}" -c "REVOKE ${right%|*} FROM ${right#*|}"
  settles 503
  "${owner[@]}" -c "GRANT ${right%|*} TO ${right#*|}"
  settles 200
done

# A check that hangs answers 503. PostgreSQL stops its statement too, so that the
# connection returns to its pool while the lock below is still held.
# The reader's check reads only catalogs that the one of the writer, which comes first, reads too.
for held in 'pg_catalog.pg_extension|kamille-api-writer' 'kamille_auth.registration|kamille-auth'; do
  # One session holds the lock, asks and counts. A new one could wait for the lock:
  # after autovacuum has been at a system catalog, PostgreSQL opens the catalogs
  # to set up the next connection. Since 16.12 and 17.8 pg_extension is one of them.
  seen=$("${owner[@]}" -qAt <<SQL
BEGIN;
LOCK TABLE ${held%|*} IN ACCESS EXCLUSIVE MODE;
\! curl -q -sS --max-time 5 -o /dev/null -w '%{http_code} ' '$base/readyz?fresh'; sleep .2
SELECT count(*) || ' ' || count(*) FILTER (WHERE state<>'idle')
  FROM pg_stat_activity WHERE application_name='${held#*|}';
ROLLBACK;
SQL
)
  # The status, then all connections of that login and the busy ones.
  [[ $seen == '503 '[1-9]*' 0' ]] || { echo "A hanging check on ${held%|*} returned $seen" >&2; exit 1; }
  assert_ready 200
done
echo "Verified that a hanging readiness check frees its connection"
finished

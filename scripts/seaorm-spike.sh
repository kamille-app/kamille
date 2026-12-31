#!/usr/bin/env bash
# The evidence for docs/proposals/seaorm.md, in a disposable database. Not part
# of CI. Arguments go to the test binary, such as the name of one test.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
if [[ -d /opt/homebrew/opt/postgresql@16/bin ]]; then export PATH="/opt/homebrew/opt/postgresql@16/bin:$PATH"; fi
dir=$(mktemp -d /tmp/km-seaorm.XXXXXXXX)
cleanup() {
  if [[ -f "$dir/db/postmaster.pid" ]]; then pg_ctl -D "$dir/db" -m fast -w stop >/dev/null || return 1; fi
  rm -rf -- "$dir"
}
trap cleanup EXIT
port=$(bun --no-env-file -e 'const s=Bun.listen({hostname:"127.0.0.1",port:0,socket:{data(){}}}); console.log(s.port); s.stop()')
bun --no-env-file -e 'console.log(crypto.randomUUID())' > "$dir/password"
initdb -D "$dir/db" -U postgres --pwfile="$dir/password" --auth-local=reject --auth-host=scram-sha-256 -E UTF8 --no-locale >/dev/null
pg_ctl -D "$dir/db" -l "$dir/log" -o "-h 127.0.0.1 -p $port -c unix_socket_directories= -c fsync=off" -w start >/dev/null
password=$(cat "$dir/password")
owner="postgres://postgres:$password@127.0.0.1:$port/postgres"
sql() { psql -X -q -v ON_ERROR_STOP=1 -d "$owner" "$@" >/dev/null; }
cargo build --locked --manifest-path api/Cargo.toml -p kamille-api --bin kamille-migrate
KAMILLE_MIGRATION_DATABASE_URL="$owner" api/target/debug/kamille-migrate
bun --no-env-file api/grants.ts | sql
sql -c "CREATE ROLE spike_reader LOGIN PASSWORD '$password' IN ROLE kamille_api_reader"
sql -f api/parity/seaorm-spike.sql
sql -c 'VACUUM ANALYZE'
SPIKE_PORT=$port SPIKE_PASSWORD=$password cargo test --locked --manifest-path api/Cargo.toml ${SPIKE_PROFILE:-} \
  -p kamille-api --test seaorm_spike -- --ignored --nocapture --test-threads=1 "$@"

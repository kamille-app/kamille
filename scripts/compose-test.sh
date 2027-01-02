#!/usr/bin/env bash
# Use an empty project, isolated networks and random credentials. Never read
# existing installation env files or the shell's application variables.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/at-exit.sh
umask 077
project=kmtest-$(openssl rand -hex 8)
scratch=$(mktemp -d)
install=$scratch/kamille
source=$(git rev-parse --absolute-git-dir)
dc() {
  env -i HOME="$HOME" PATH="$PATH" DOCKER_CONFIG="${DOCKER_CONFIG:-$HOME/.docker}" \
    docker compose --env-file "$install/.env" -p "$project" "$@"
}
# Run the block that follows this marker in the backup guide, as it is written.
documented() {
  sh scripts/doc-block.sh "compose-test: $1" docs/backup.md >"$scratch/$1.sh"
  (cd "$install" && env -i HOME="$HOME" PATH="$PATH" DOCKER_CONFIG="${DOCKER_CONFIG:-$HOME/.docker}" \
    COMPOSE_PROJECT_NAME="$project" GIT_DIR="$source" sh -e "$scratch/$1.sh")
}
stack() { dc -f "$install/compose.yaml" "$@"; }
cleanup() {
  # Compose needs the settings to remove the project.
  if [[ ! -f "$install/.env" && -f "$scratch/restored.env" ]]; then
    cp "$scratch/restored.env" "$install/.env"
  fi
  if [[ -f "$install/.env" ]]; then
    stack down -v --remove-orphans >/dev/null 2>&1 || true
  fi
  for image in "$project-api" "$project-web" "$project-storage-init"; do
    docker image rm "$image" >/dev/null 2>&1 || true
  done
  rm -rf "$scratch"
}
at_exit cleanup
mkdir "$install"
cp compose.yaml "$install/"
sh scripts/configure.sh "$install/.env"
printf 'KAMILLE_API_IMAGE=%s-api\nKAMILLE_WEB_IMAGE=%s-web\n' "$project" "$project" >>"$install/.env"
dc -f compose.build.yaml build api web
stack up -d --build
ready() {
  curl --noproxy '*' --silent --show-error --fail --retry 15 --retry-all-errors --retry-delay 1 http://localhost:8080/readyz >/dev/null
}
ready
python3 -I scripts/compose-page.py
test "$(stack exec -T redis id -u)" != 0
cli() { stack run --rm -T --no-deps cli "$@"; }
cli registrations status | grep '^open '
cli registrations close | grep '^closed '
email=reader@example.invalid
openssl rand -hex 24 >"$scratch/pass"
cli users create "$email" reader Sample Reader <"$scratch/pass"
python3 -I scripts/compose-http.py upload <"$scratch/pass" >"$scratch/session"
test -s "$scratch/session"
cli users disable "$email"
head -n 1 "$scratch/session" | python3 -I scripts/compose-http.py revoked
cli users enable "$email"
openssl rand -hex 24 >"$scratch/pass"
cli users reset-password "$email" <"$scratch/pass"
# Back up with the documented commands, which also stop the stack. Then restart
# on retained volumes, including migration and object-store setup.
cp .env.integrations.example "$install/.env.integrations"
stack exec -T redis redis-cli set compose-test:backup kept | grep -qx OK
documented back-up
stack up -d
ready
cli registrations status | grep '^closed '
stack run --rm -T --no-deps migrate migrate-deploy | grep '^Catalog added or updated 0 exercises and retired 0$'
ready
python3 -I scripts/compose-http.py login <"$scratch/pass"
cli registrations open | grep '^open '
# A server that must not save: people sign in and read, and every change is refused.
cp "$install/.env.integrations" "$scratch/writable"
echo 'KAMILLE_API_WRITER_PAUSED=1' >>"$install/.env.integrations"
stack up -d api
ready
python3 -I scripts/compose-http.py paused <"$scratch/pass"
mv "$scratch/writable" "$install/.env.integrations"
stack up -d api
ready
# Behind HTTPS, the API records the address that the web container saw. Once
# the TLS proxy is listed, it records the address that this proxy added.
site=https://journal.example.org
setting() {
  grep -q "^$1=" "$install/.env"
  sed "s|^$1=.*|$1=$2|" "$install/.env" >"$scratch/next.env"
  mv "$scratch/next.env" "$install/.env"
}
setting KAMILLE_PUBLIC_ORIGIN "$site"
setting KAMILLE_LOCAL_HTTP 0
signed_in_from() {
  stack up -d
  ready
  python3 -I scripts/compose-http.py login "$site" <"$scratch/pass"
  address=$(stack exec -T db psql -U postgres -d kamille -Atc \
    'SELECT ip_address FROM public.session ORDER BY created_at DESC LIMIT 1')
  if [[ "$address" != "$1" ]]; then
    echo "The API recorded $address, expected $1" >&2
    return 1
  fi
}
transport() {
  curl --noproxy '*' --silent --show-error --fail --head http://localhost:8080/privacy |
    tr -d '\r' | grep -ix "strict-transport-security: $1"
}
# The gateway of the front network. Docker Desktop can show another address.
signed_in_from 172.16.83.1
transport 'max-age=31536000'
setting KAMILLE_WEB_TRUSTED_PROXIES 172.16.83.1
echo 'KAMILLE_HSTS=max-age=600; includeSubDomains' >>"$install/.env"
signed_in_from 198.51.100.7
transport 'max-age=600; includeSubDomains'
echo 'KAMILLE_WEB_PORT=8081' >>"$install/.env"
stack up -d web
curl --noproxy '*' --silent --show-error --fail --retry 15 --retry-all-errors --retry-delay 1 http://localhost:8081/readyz >/dev/null
# Delete everything, including the settings, and restore the backup. The state
# of the registrations and .env must be the ones from before the later changes.
stack down -v
rm -rf "$install"
mkdir "$install"
cp compose.yaml "$install/"
documented restore
grep -qx 'KAMILLE_PUBLIC_ORIGIN=http://localhost:8080' "$install/.env"
cmp .env.integrations.example "$install/.env.integrations"
test "$(cat "$scratch/kamille-backup-1/revision")" = "$(git rev-parse HEAD)"
# A second restore must be refused, and must leave nothing behind that points
# at the installation that is now there.
refused() {
  if documented restore >"$scratch/refused" 2>&1; then
    echo 'The restore did not refuse an existing installation' >&2
    return 1
  fi
  if ! grep -qx "Refused: $1" "$scratch/refused" || grep -qx 'Checks passed' "$scratch/refused"; then
    cat "$scratch/refused" >&2
    return 1
  fi
}
cp "$install/.env" "$scratch/restored.env"
refused 'this folder has an .env'
cmp "$install/.env" "$scratch/restored.env"
rm "$install/.env" "$install/.env.integrations"
refused 'the database is not empty'
test "$(ls -A "$install")" = compose.yaml
cp "$scratch/restored.env" "$install/.env"
# The guide downloads published application images before it goes offline. Use
# two small images that are already here to check the command and its services.
small=$(sed -n 's/^ *image: \(redis:.*\)$/\1/p' compose.yaml | head -n 1)
printf 'KAMILLE_API_IMAGE=%s\nKAMILLE_WEB_IMAGE=%s\n' "$small" "$small" >"$scratch/pull.env"
dc --env-file "$scratch/pull.env" -f "$install/compose.yaml" pull api web
stack up -d --build storage-init
stack up -d
ready
cli registrations status | grep '^closed '
stack exec -T redis redis-cli get compose-test:backup | grep -qx kept
{ cat "$scratch/pass"; tail -n 1 "$scratch/session"; } | python3 -I scripts/compose-http.py restored
documented remove
test -z "$(stack ps -aq)"
for kind in 'container ls -a' 'volume ls' 'network ls'; do
  # shellcheck disable=SC2086
  left=$(docker $kind -q --filter "label=com.docker.compose.project=$project")
  if [[ -n "$left" ]]; then
    echo "The documented removal left something in: docker $kind" >&2
    exit 1
  fi
done
for image in "$project-api" "$project-web" "$project-storage-init"; do
  if docker image inspect "$image" >/dev/null 2>&1; then
    echo "The documented removal left the image $image" >&2
    exit 1
  fi
done
echo 'Compose passed the page policy, signup controls, login, signed upload and download, revocation, restart, a repeated deploy migration, visitor addresses, backup, restore and removal.'
finished

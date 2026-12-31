#!/usr/bin/env bash
# Use an empty project, isolated networks and random credentials. Never read
# existing installation env files or the shell's application variables.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
project=kmtest-$(openssl rand -hex 8)
scratch=$(mktemp -d)
dc() {
  env -i HOME="$HOME" PATH="$PATH" DOCKER_CONFIG="${DOCKER_CONFIG:-$HOME/.docker}" \
    docker compose --env-file "$scratch/test.env" -p "$project" "$@"
}
stack() { dc -f "$scratch/compose.yaml" "$@"; }
cleanup() {
  if [[ -f "$scratch/test.env" ]]; then
    stack down -v --remove-orphans >/dev/null 2>&1 || true
  fi
  for image in "$project-api" "$project-web" "$project-storage-init"; do
    docker image rm "$image" >/dev/null 2>&1 || true
  done
  rm -rf "$scratch"
}
trap cleanup EXIT
cp compose.yaml "$scratch/"
sh scripts/configure.sh "$scratch/test.env"
printf 'KAMILLE_API_IMAGE=%s-api\nKAMILLE_WEB_IMAGE=%s-web\n' "$project" "$project" >>"$scratch/test.env"
dc -f compose.build.yaml build api web
stack up -d --build
ready() {
  curl --noproxy '*' --silent --show-error --fail --retry 15 --retry-all-errors --retry-delay 1 http://localhost:8080/readyz >/dev/null
}
ready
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
python3 -I scripts/compose-http.py revoked <"$scratch/session"
cli users enable "$email"
openssl rand -hex 24 >"$scratch/pass"
cli users reset-password "$email" <"$scratch/pass"
# Restart on retained volumes, including migration and object-store setup.
stack down
stack up -d
ready
cli registrations status | grep '^closed '
stack run --rm -T --no-deps migrate migrate-deploy | grep '^Catalog added or updated 0 exercises and retired 0$'
ready
python3 -I scripts/compose-http.py login <"$scratch/pass"
cli registrations open | grep '^open '
# Behind HTTPS, the API records the address that the web container saw. Once
# the TLS proxy is listed, it records the address that this proxy added.
site=https://journal.example.org
setting() {
  grep -q "^$1=" "$scratch/test.env"
  sed "s|^$1=.*|$1=$2|" "$scratch/test.env" >"$scratch/next.env"
  mv "$scratch/next.env" "$scratch/test.env"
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
echo 'KAMILLE_HSTS=max-age=600; includeSubDomains' >>"$scratch/test.env"
signed_in_from 198.51.100.7
transport 'max-age=600; includeSubDomains'
echo 'Compose passed signup controls, login, signed upload and download, revocation, restart, a repeated deploy migration and visitor addresses.'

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
echo 'Compose passed signup controls, login, signed upload and download, revocation, restart and a repeated deploy migration.'

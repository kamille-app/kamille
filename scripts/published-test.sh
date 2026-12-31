#!/usr/bin/env bash
# Rehearse the installation guide with the published images: install, upgrade,
# put each documented TLS proxy in front, and go back to the old release. Uses
# a new project, random credentials and no registry login. Needs ports 80, 443
# and 8080 and a Docker that offers host networking, like the one in CI.
set -euo pipefail
cd "$(dirname "$0")/.."
umask 077
repository=$PWD
# Any published release with the current networks. The upgrade starts from it.
old=bd3d5b03caf43321045615346982760176c5f94df8ca75e9c56c830339ec40d5
project=kmtest-$(openssl rand -hex 8)
scratch=$(mktemp -d)
install=$scratch/kamille
mkdir "$scratch/docker"
# Run a command in the installation folder, without the settings of this shell.
inside() {
  (cd "$install" && env -i HOME="$HOME" PATH="$PATH" DOCKER_CONFIG="$scratch/docker" \
    COMPOSE_PROJECT_NAME="$project" "$@")
}
documented() {
  sh scripts/doc-block.sh "compose-test: $1" docs/backup.md >"$scratch/$1.sh"
  inside sh -e "$scratch/$1.sh"
}
cleanup() {
  docker rm -f "$project-proxy" >/dev/null 2>&1 || true
  if [[ ! -f "$install/.env" && -f "$scratch/kamille-backup-1/.env" ]]; then
    cp "$scratch/kamille-backup-1/.env" "$install/.env"
  fi
  if [[ -f "$install/.env" ]]; then
    inside docker compose down -v --remove-orphans >/dev/null 2>&1 || true
  fi
  docker image rm "$project-storage-init" >/dev/null 2>&1 || true
  rm -rf "$scratch"
}
trap cleanup EXIT
probe() { python3 -I scripts/compose-http.py "$@"; }
start() {
  inside docker compose up -d --build
  curl --noproxy '*' --silent --show-error --fail --retry 30 --retry-all-errors --retry-delay 1 http://localhost:8080/readyz >/dev/null
}
running() {
  test "$(git -C "$install" rev-parse HEAD)" = "$1"
  test "$(curl --noproxy '*' --silent --fail http://localhost:8080/ | wc -c)" -gt 0
  test "$(inside docker compose ps --format '{{.Image}}' api web | grep -c '^ghcr.io/kamille-app/.*@sha256:')" = 2
}
git clone --quiet https://github.com/kamille-app/kamille.git "$install"
inside sh scripts/configure.sh
inside sh "$repository/scripts/use-release.sh" "$old"
start
running "$old"
openssl rand -hex 24 >"$scratch/pass"
inside docker compose run --rm -T cli users create reader@example.invalid reader Sample Reader <"$scratch/pass"
inside docker compose run --rm -T cli registrations close
probe upload <"$scratch/pass" >"$scratch/session"
first=$(tail -n 1 "$scratch/session")
restored() { printf '%s\n%s\n' "$(cat "$scratch/pass")" "$first" | probe restored "$@"; }

documented back-up
inside sh "$repository/scripts/use-release.sh"
new=$(git -C "$install" rev-parse HEAD)
test "$new" != "$old"
start
running "$new"
restored
echo "Memory and disk after sign-in and an upload, release $new"
docker stats --no-stream --format '{{.Name}} {{.MemUsage}} {{.CPUPerc}}'
docker image ls --format '{{.Repository}} {{.Size}}'
docker system df

# The documented settings and proxy files for an HTTPS address.
site=https://kamille.example.org
grep -Ev '^(KAMILLE_PUBLIC_ORIGIN|KAMILLE_LOCAL_HTTP|KAMILLE_WEB_TRUSTED_PROXIES)=' "$install/.env" >"$scratch/https.env"
printf '%s\n' "KAMILLE_PUBLIC_ORIGIN=$site" KAMILLE_LOCAL_HTTP=0 KAMILLE_WEB_TRUSTED_PROXIES=172.16.83.1 >>"$scratch/https.env"
mv "$scratch/https.env" "$install/.env"
start
sh scripts/doc-block.sh 'published-test: caddy' docs/self-hosting.md >"$scratch/site.caddy"
sh scripts/doc-block.sh 'published-test: nginx' docs/self-hosting.md >"$scratch/site.nginx"
# Caddy makes its own certificate here instead of asking a public authority.
{ printf '{\n\tlocal_certs\n\tskip_install_trust\n}\n'; cat "$scratch/site.caddy"; } >"$scratch/Caddyfile"
mkdir -p "$scratch/live/kamille.example.org"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=kamille.example.org \
  -keyout "$scratch/live/kamille.example.org/privkey.pem" -out "$scratch/live/kamille.example.org/fullchain.pem" 2>/dev/null
chmod -R a+rX "$scratch/live" "$scratch/Caddyfile" "$scratch/site.nginx"
# The proxy container must be able to read the two mounted paths.
chmod a+x "$scratch"
behind() {
  for attempt in {1..30}; do
    if curl --noproxy '*' --silent --fail --insecure --resolve kamille.example.org:443:127.0.0.1 "$site/readyz"; then break; fi
    if [[ "$attempt" == 30 ]]; then
      docker logs "$project-proxy" >&2
      return 1
    fi
    sleep 1
  done
  # Another host name must not reach Kamille, and HTTP must lead to HTTPS.
  if curl --noproxy '*' --silent --fail --insecure --resolve other.example.org:443:127.0.0.1 https://other.example.org/readyz; then
    echo 'The proxy answered for another host name' >&2
    return 1
  fi
  curl --noproxy '*' --silent --head --resolve kamille.example.org:80:127.0.0.1 http://kamille.example.org/privacy |
    tr -d '\r' | grep -ix "location: $site/privacy"
  probe upload "$site" tls <"$scratch/pass" >"$scratch/session"
  # The request claims other addresses. The one that connected must count.
  address=$(inside docker compose exec -T db psql -U postgres -d kamille -Atc \
    'SELECT ip_address FROM public.session ORDER BY created_at DESC LIMIT 1')
  if [[ "$address" != 127.0.0.1 ]]; then
    echo "The API recorded $address, expected 127.0.0.1" >&2
    return 1
  fi
  docker rm -f "$project-proxy" >/dev/null
}
docker run -d --name "$project-proxy" --network host -v "$scratch/Caddyfile:/etc/caddy/Caddyfile:ro" caddy:2.11.9-alpine >/dev/null
behind
docker run -d --name "$project-proxy" --network host -v "$scratch/site.nginx:/etc/nginx/conf.d/default.conf:ro" \
  -v "$scratch/live:/etc/letsencrypt/live:ro" nginx:1.28-alpine >/dev/null
behind

# Go back as the backup guide describes: delete, move the settings away, take
# the source of the backup and restore. The backup names the old images.
inside docker compose down -v
mv "$install/.env" "$scratch/later.env"
git -C "$install" -c advice.detachedHead=false checkout --quiet "$(cat "$scratch/kamille-backup-1/revision")"
documented restore
start
running "$old"
restored
echo 'The published images passed installation, upgrade, both TLS proxies and the way back.'

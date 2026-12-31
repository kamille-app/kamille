#!/usr/bin/env bash
# Rehearse the installation guide with the published images: install, take an
# old release, upgrade, put each documented TLS proxy in front, and go back.
# Uses a new project, random credentials and no registry login. Needs Linux,
# port 8080 and a Docker that offers host networking, like the one in CI.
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
clean() {
  env -i HOME="$HOME" PATH="$PATH" DOCKER_CONFIG="$scratch/docker" \
    COMPOSE_PROJECT_NAME="$project" GIT_CONFIG_GLOBAL="$scratch/gitconfig" "$@"
}
inside() { (cd "$install" && clean "$@"); }
documented() {
  sh scripts/doc-block.sh "compose-test: $1" docs/backup.md >"$scratch/$1.sh"
  inside sh -e "$scratch/$1.sh"
}
# Take a release as the guide says, from whatever is checked out. The guide
# puts the commit at the end of the last line.
release() {
  sh scripts/doc-block.sh 'published-test: release' docs/self-hosting.md |
    sed "\$s/\$/${1:+ $1}/" >"$scratch/release.sh"
  inside sh -e "$scratch/release.sh"
}
listeners() { ss -Hltnp "sport = :$1"; }
port() {
  python3 -Ic 'import socket; s = socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])'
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
if [[ -n "$(listeners 8080)" ]]; then
  echo 'Port 8080 is in use. The guide needs it, so stop this first:' >&2
  listeners 8080 >&2
  exit 1
fi
# The guides fetch from GitHub. Give them a copy in which main is this
# checkout, so that they get its version of the script.
git clone --quiet --bare https://github.com/kamille-app/kamille.git "$scratch/origin.git"
git -C "$scratch/origin.git" fetch --quiet "$repository" +HEAD:refs/heads/main
git config --file "$scratch/gitconfig" "url.$scratch/origin.git.insteadOf" https://github.com/kamille-app/kamille.git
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
echo 'Install the newest release as the README says'
sh scripts/doc-block.sh 'published-test: install' README.md >"$scratch/install.sh"
(cd "$scratch" && clean sh -e "$scratch/install.sh")
new=$(git -C "$install" rev-parse HEAD)
test "$new" != "$old"
running "$new"

echo 'Start over with an old release'
inside docker compose down -v
release "$old"
# Installations from before this script existed do not have it either.
test ! -e "$install/scripts/use-release.sh"
start
running "$old"
openssl rand -hex 24 >"$scratch/pass"
inside docker compose run --rm -T cli users create reader@example.invalid reader Sample Reader <"$scratch/pass"
inside docker compose run --rm -T cli registrations close
probe upload <"$scratch/pass" >"$scratch/session"
first=$(tail -n 1 "$scratch/session")
restored() { printf '%s\n%s\n' "$(cat "$scratch/pass")" "$first" | probe restored "$@"; }

echo 'Back up and upgrade'
documented back-up
release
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
# Something on the machine can hold ports 80 and 443. Use free ones, which
# visitors do not see: they still ask for the address without a port.
http=$(port)
https=$(port)
sh scripts/doc-block.sh 'published-test: caddy' docs/self-hosting.md >"$scratch/site.caddy"
sh scripts/doc-block.sh 'published-test: nginx' docs/self-hosting.md |
  sed -e "s/listen 80\b/listen $http/" -e "s/listen 443\b/listen $https/" >"$scratch/site.nginx"
test "$(grep -c "listen $http\b" "$scratch/site.nginx")" = 2
test "$(grep -c "listen $https\b" "$scratch/site.nginx")" = 2
# Caddy makes its own certificate here instead of asking a public authority.
{
  printf '{\n\tlocal_certs\n\tskip_install_trust\n\thttp_port %s\n\thttps_port %s\n}\n' "$http" "$https"
  cat "$scratch/site.caddy"
} >"$scratch/Caddyfile"
mkdir -p "$scratch/live/kamille.example.org"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj /CN=kamille.example.org \
  -keyout "$scratch/live/kamille.example.org/privkey.pem" -out "$scratch/live/kamille.example.org/fullchain.pem" 2>/dev/null
chmod -R a+rX "$scratch/live" "$scratch/Caddyfile" "$scratch/site.nginx"
# The proxy container must be able to read the two mounted paths.
chmod a+x "$scratch"
visit() {
  curl --noproxy '*' --silent --insecure --max-time 20 \
    --connect-to "::127.0.0.1:$https" "$@"
}
visit_http() { curl --noproxy '*' --silent --head --max-time 20 --connect-to "::127.0.0.1:$http" "$@" | tr -d '\r'; }
behind() {
  for attempt in {1..30}; do
    if visit --fail "$site/readyz"; then break; fi
    if [[ "$attempt" == 30 ]]; then
      echo "The $1 example does not answer. Listening on its ports $http and $https:" >&2
      listeners "$http" >&2
      listeners "$https" >&2
      docker logs "$project-proxy" >&2
      return 1
    fi
    sleep 1
  done
  # Another host name must not reach Kamille, and HTTP must lead to HTTPS.
  if visit https://other.example.org/readyz; then
    echo "The $1 example answered HTTPS for another host name" >&2
    return 1
  fi
  visit_http http://kamille.example.org/privacy | grep -ix "location: $site/privacy"
  # nginx refuses other names here too. Caddy leads them to HTTPS, which refuses.
  other=$(visit_http http://other.example.org/privacy) || true
  if [[ "$1" == nginx && -n "$other" ]] || grep -i 'kamille' <<<"$other"; then
    echo "The $1 example answered HTTP for another host name: $other" >&2
    return 1
  fi
  probe upload "$site" "$https" <"$scratch/pass" >"$scratch/session"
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
behind Caddy
docker run -d --name "$project-proxy" --network host -v "$scratch/site.nginx:/etc/nginx/conf.d/default.conf:ro" \
  -v "$scratch/live:/etc/letsencrypt/live:ro" nginx:1.28-alpine >/dev/null
behind nginx

echo 'Go back to the old release'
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

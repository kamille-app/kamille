#!/bin/sh
# Prepare this installation for a published release. Without an argument, take
# the newest one. Otherwise take the full commit of a release. Downloads both
# images, checks out the matching source and names the images in .env by digest.
# Starts and stops nothing. See docs/self-hosting.md.
#
# An older release may not contain this file, so checking one out removes it.
# To upgrade, the guide runs a copy of the newest version inside .git instead.
set -eu
# The checkout can replace this file, so read all of it before running it.
main() {
  tag=${1:-latest}
  if ! printf '%s\n' "$tag" | grep -Eqx 'latest|[0-9a-f]{40}([0-9a-f]{24})?'; then
    echo 'Give the full commit of a release, or nothing for the newest one.' >&2
    exit 1
  fi
  if [ ! -f compose.yaml ] || [ ! -f .env ]; then
    echo 'Run this in the installation folder, after scripts/configure.sh.' >&2
    exit 1
  fi
  api=ghcr.io/kamille-app/kamille-api
  web=ghcr.io/kamille-app/kamille-web
  for image in "$api" "$web"; do
    docker pull --quiet "$image:$tag" >/dev/null
  done
  revision=$(label "$api:$tag")
  # The two tags move one after the other, so they can differ for a moment.
  if [ -z "$revision" ] || [ "$revision" != "$(label "$web:$tag")" ]; then
    echo 'The two images are from different releases. Try again in a few minutes.' >&2
    exit 1
  fi
  if [ "$tag" != latest ] && [ "$revision" != "$tag" ]; then
    echo "The images of $tag were built from $revision." >&2
    exit 1
  fi
  api_digest=$(digest "$api" "$tag")
  web_digest=$(digest "$web" "$tag")
  if ! git cat-file -e "$revision^{commit}" 2>/dev/null; then
    git fetch --quiet origin "$revision"
  fi
  git -c advice.detachedHead=false checkout --quiet "$revision"
  umask 077
  grep -Ev '^KAMILLE_(API|WEB)_IMAGE=' .env >.env.next
  printf 'KAMILLE_API_IMAGE=%s\nKAMILLE_WEB_IMAGE=%s\n' "$api_digest" "$web_digest" >>.env.next
  mv .env.next .env
  echo "Ready to start release $revision"
  exit 0
}
label() {
  docker image inspect --format '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$1"
}
digest() {
  docker image inspect --format '{{range .RepoDigests}}{{println .}}{{end}}' "$1:$2" | grep -m 1 "^$1@sha256:"
}
main "$@"

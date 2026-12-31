#!/bin/sh
# Start the web container. Check the settings that the Caddyfile inserts like
# the static build checks VITE_KAMILLE_HSTS and VITE_KAMILLE_STORAGE_ORIGIN.
# Use the default when a setting is empty.
set -eu
# grep checks each line, so turn a line break into a character it refuses.
matches() {
  printf '%s' "$1" | tr '\n' '|' | grep -Eqx "$2"
}
if [ -z "${KAMILLE_HSTS:-}" ]; then
  unset KAMILLE_HSTS
elif ! matches "$KAMILLE_HSTS" \
  'max-age=[0-9]{1,10}(; includeSubDomains(; preload)?)?'; then
  echo 'KAMILLE_HSTS must look like "max-age=31536000; includeSubDomains"' >&2
  exit 1
fi
# Unlike the build, accept the default of compose.yaml and local HTTP.
if [ -z "${KAMILLE_STORAGE_ORIGIN:-}" ]; then
  unset KAMILLE_STORAGE_ORIGIN
elif ! matches "$KAMILLE_STORAGE_ORIGIN" \
  'https:|https?://[a-z0-9.*-]+(:[0-9]{1,5})?'; then
  echo 'KAMILLE_STORAGE_ORIGIN must look like "https://storage.example.org", without a path' >&2
  exit 1
fi
# Keep prior immutable chunks on the /data volume for open tabs across upgrades.
cp -n /opt/assets/* /data/assets/
exec caddy run --config /etc/caddy/Caddyfile

#!/bin/sh
# Start the web container. Accept the same values as VITE_KAMILLE_HSTS in
# scripts/spa/headers.ts, and use the default when the setting is empty.
set -eu
if [ -z "${KAMILLE_HSTS:-}" ]; then
  unset KAMILLE_HSTS
elif printf '%s\n' "$KAMILLE_HSTS" |
  grep -Eqvx 'max-age=[0-9]{1,10}(; includeSubDomains(; preload)?)?'; then
  echo 'KAMILLE_HSTS must look like "max-age=31536000; includeSubDomains"' >&2
  exit 1
fi
# Keep prior immutable chunks on the /data volume for open tabs across upgrades.
cp -n /opt/assets/* /data/assets/
exec caddy run --config /etc/caddy/Caddyfile

#!/usr/bin/env bash
# Look up the locked dependencies of one source tree in the public OSV data.
# This sends only package names and versions and builds nothing. It prints one
# sorted "package version advisory" line for each match, or nothing.
# Usage: scripts/advisories.sh <osv-scanner> [directory]
set -euo pipefail
scanner=$1
root=${2:-.}
status=0
found=$("$scanner" scan source --format json --no-resolve \
  --no-call-analysis=all --lockfile "Cargo.lock:$root/api/Cargo.lock" \
  --lockfile "bun.lock:$root/web/bun.lock") || status=$?
# 1 means that there are matches. Anything higher is a failed lookup.
[[ $status -le 1 ]] || exit "$status"
# Several databases can describe one problem. Prefer the RustSec name.
jq -r '.results[]?.packages[] | .package as $package | .groups[].ids |
  "\($package.name) \($package.version) \(
    (map(select(startswith("RUSTSEC-"))) + .)[0])"' <<<"$found" | LC_ALL=C sort -u

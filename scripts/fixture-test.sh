#!/usr/bin/env bash
# Run the ignored tests of a package that match a filter. Fail before that when
# there are none, so that a renamed or moved test is not left out unnoticed.
# Usage: scripts/fixture-test.sh PACKAGE FILTER CARGO_OPTION...
set -euo pipefail
cd "$(dirname "$0")/.."
package=$1 filter=$2
shift 2
tests=(cargo test --locked --manifest-path api/Cargo.toml -p "$package" "$@" "$filter" -- --ignored)
found=$("${tests[@]}" --list)
grep -q ': test$' <<<"$found" || { echo "Missing fixture test: $filter in $package ($*)" >&2; exit 1; }
scripts/ran-tests.sh "${tests[@]}"

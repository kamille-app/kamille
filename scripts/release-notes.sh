#!/bin/sh
# Print the notes of one version from CHANGELOG.md. Fails for a version without
# a date, so that nothing is released before its notes are final.
set -eu
version=$1
if ! printf '%s\n' "$version" | grep -Eqx '(0|[1-9][0-9]*)(\.(0|[1-9][0-9]*)){2}'; then
  echo 'Give a version such as 0.1.0' >&2
  exit 1
fi
awk -v version="$version" '
  found && /^## / { exit }
  found { print; next }
  $1 == "##" && $2 == version && $3 ~ /^\([0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]\)$/ && NF == 3 { found = 1 }
  END { if (!found) { print "CHANGELOG.md has no dated entry for " version > "/dev/stderr"; exit 1 } }
' "${2:-CHANGELOG.md}"

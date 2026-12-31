#!/bin/sh
# Print the code block that follows <!-- NAME --> in a guide, as it is written.
# The rehearsals run these blocks, so the guides cannot drift from what works.
set -eu
awk -v marker="<!-- $1 -->" '
  { sub(/^ +/, "") }
  $0 == marker { found = 1; next }
  found && !block && /^```/ { block = 1; next }
  block && $0 == "```" { done = 1; exit }
  block
  END { exit !done }' "$2"

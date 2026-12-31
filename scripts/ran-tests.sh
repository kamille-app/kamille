#!/usr/bin/env bash
# Run a Rust test command and fail when it ran no test. A filter that matches
# nothing exits successfully.
# Usage: scripts/ran-tests.sh COMMAND...
set -euo pipefail
"$@" | awk '
  { print; fflush() }
  /^test result:/ && !/ 0 passed; 0 failed;/ { ran = 1 }
  END { if (!ran) { print "No test ran" | "cat >&2"; exit 1 } }
'

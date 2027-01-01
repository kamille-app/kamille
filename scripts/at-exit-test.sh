#!/usr/bin/env bash
# Test at-exit.sh with the Bash that runs this: an error anywhere gives a code other
# than 0, and the cleanup runs. On macOS run it with /bin/bash, which is version 3.2.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/at-exit.sh
folder=$(mktemp -d "${TMPDIR:-/tmp}/at-exit-test.XXXXXXXX")
cleanup() { rm -rf -- "$folder"; }
at_exit cleanup

# Usage: ends EXPECTED STEP [CLEANUP]. EXPECTED is a code, or "bad" for any except 0.
ends() {
  local code=0
  rm -f "$folder"/{cleaned,after}
  cat >"$folder/script" <<SCRIPT
set -euo pipefail
source scripts/at-exit.sh
cleanup() {
  touch "$folder/cleaned"
  ${3:-:}
  touch "$folder/after"
}
at_exit cleanup
$2
finished
SCRIPT
  # The braces keep the message about a killed process away.
  { "$BASH" "$folder/script" >"$folder/out" 2>&1 || code=$?; } 2>/dev/null
  if [[ ! -e $folder/cleaned || ($1 == bad && $code == 0) || ($1 != bad && $1 != "$code") ]]; then
    printf 'Ended with %s, expected %s, after: %s %s\n' "$code" "$1" "$2" "${3:-}" >&2
    cat "$folder/out" >&2
    exit 1
  fi
}
ends 0 'true'
ends 0 'finished; exit 0'
ends 7 '(exit 7)'
ends 7 'exit 7'
ends bad 'false'
ends bad 'false | true'
# Without `finished` the end was not reached, whatever Bash says.
ends bad 'exit 0'
ends bad 'echo "$missing"'
ends bad 'value=$missing'
ends bad 'step() { echo "$missing"; }; step'
ends bad 'echo "${missing:?}"'
ends bad 'source "./missing"'
ends bad 'eval "if"'
ends bad 'readonly value=1; value=2'
ends bad 'kill -TERM $$; sleep 5'
# A subshell that stops must not let the script go on.
ends bad '(at_exit true; echo "$missing"; finished)'
ends bad '(at_exit true; false; finished)'
ends bad '(at_exit false; finished)'
ends 0 '(at_exit true; finished)'
# An error in the cleanup.
ends bad 'true' 'false'
ends bad 'true' 'return 1'
ends bad 'true' 'echo "$missing"'
ends bad 'echo "$missing"' 'echo "$missing"'
ends 7 'exit 7' 'true'

# A trap of its own would bring the old behaviour back.
if grep -rnE "^[^#]*\btrap .*\b(EXIT|0)\b" api scripts web/*.sh --include='*.sh' --exclude='at-exit*.sh' --exclude-dir={target,node_modules}; then
  echo "Use at_exit from scripts/at-exit.sh instead of a trap on EXIT." >&2
  exit 1
fi
echo "Every error ends with a code other than 0 (Bash $BASH_VERSION)"
finished

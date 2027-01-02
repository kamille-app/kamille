# shellcheck shell=bash
# To source. Run tests beside each other that mostly wait, for a limit in seconds or for
# another process. TESTS_AT_ONCE says how many, 1 is one after the other. Needs `set -e`.
# Usage: beside FOLDER NAME COMMAND... for each, then `beside_passed FOLDER`.
# Call `beside_stop` first when the script cleans up.
beside_at_once=${TESTS_AT_ONCE:-4}
beside_names=
beside_pids=
[[ $beside_at_once =~ ^[1-9][0-9]?$ ]] || { echo "TESTS_AT_ONCE has to be a number from 1 to 99." >&2; exit 2; }

beside() {
  local folder=$1 name=$2 began running pid
  shift 2
  while :; do
    running=0
    for pid in $beside_pids; do
      if kill -0 "$pid" 2>/dev/null; then running=$((running + 1)); fi
    done
    ((running >= beside_at_once)) || break
    sleep .2
  done
  began=$SECONDS
  # Only a command that came to its end leaves the second file.
  ("$@"; echo "$((SECONDS - began))" >"$folder/$name.seconds") >"$folder/$name.out" 2>&1 &
  beside_pids+=" $!"
  beside_names+=" $name"
}

# Wait for all of them, show what each one wrote, and fail if one of them did.
beside_passed() {
  local folder=$1 name pid failed=
  for pid in $beside_pids; do wait "$pid" || true; done
  for name in $beside_names; do
    echo "== $name"
    cat "$folder/$name.out"
  done
  for name in $beside_names; do
    if [[ -f "$folder/$name.seconds" ]]; then
      echo "== $name took $(<"$folder/$name.seconds") s"
    else
      failed+=" $name"
    fi
  done
  beside_names= beside_pids=
  [[ -z $failed ]] || { echo "These failed:$failed" >&2; return 1; }
}

# End those that still run, with everything that they started, the last ones first.
beside_stop() {
  local pid
  for pid in $beside_pids; do beside_end "$pid"; done
  for pid in $beside_pids; do wait "$pid" 2>/dev/null || true; done
}
beside_end() {
  local child
  for child in $(pgrep -P "$1"); do beside_end "$child"; done
  kill "$1" 2>/dev/null || true
}

# shellcheck shell=bash
# To source. Run tests beside each other that mostly wait, for a limit in seconds or for
# another process. TESTS_AT_ONCE says how many, 1 is one after the other. Needs `set -e`.
# Usage: beside FOLDER NAME COMMAND... for each, then `beside_passed`.
# Call `beside_stop` first when the script cleans up. If some still run then, it shows what
# all have written. One that takes longer than TEST_SECONDS ends the script, before CI
# ends the job without a word about it.
beside_at_once=${TESTS_AT_ONCE:-4} beside_seconds=${TEST_SECONDS:-600}
beside_files=() beside_pids=() beside_began=() beside_shown=0
[[ $beside_at_once =~ ^[1-9][0-9]?$ ]] || { echo "TESTS_AT_ONCE has to be a number from 1 to 99." >&2; exit 2; }
[[ $beside_seconds =~ ^[1-9][0-9]*$ ]] || { echo "TEST_SECONDS has to be a number." >&2; exit 2; }

beside() {
  local file=$1/$2
  shift 2
  beside_wait "$beside_at_once"
  # A command that ended leaves the first file, and one that did all its work the second.
  (
    set +e
    (
      set -e
      began=$SECONDS
      "$@"
      echo "$((SECONDS - began))" >"$file.seconds"
    )
    : >"$file.ended"
  ) >"$file.out" 2>&1 &
  beside_pids+=($!) beside_files+=("$file") beside_began+=("$SECONDS")
}

# Wait until fewer than so many run.
beside_wait() {
  local i running
  while :; do
    running=0
    for ((i = 0; i < ${#beside_pids[@]}; i++)); do
      beside_runs "$i" || continue
      running=$((running + 1))
      if ((SECONDS - beside_began[i] > beside_seconds)); then
        echo "${beside_files[i]##*/} takes longer than $beside_seconds seconds." >&2
        return 1
      fi
    done
    ((running >= $1)) || return 0
    sleep .2
  done
}
beside_runs() { [[ ! -f ${beside_files[$1]}.ended ]] && kill -0 "${beside_pids[$1]}" 2>/dev/null; }

beside_show() {
  local file
  ((beside_shown == 0)) || return 0
  beside_shown=1
  for file in ${beside_files[@]+"${beside_files[@]}"}; do
    echo "== ${file##*/}"
    cat "$file.out"
  done
}

# Wait for all of them, show what each one wrote, and fail if one of them did.
beside_passed() {
  local file failed=
  beside_wait 1
  beside_show
  for file in ${beside_files[@]+"${beside_files[@]}"}; do
    if [[ -f $file.seconds ]]; then
      echo "== ${file##*/} took $(<"$file.seconds") s"
    else
      failed+=" ${file##*/}"
    fi
  done
  [[ -z $failed ]] || { echo "These failed:$failed" >&2; return 1; }
}

# End those that still run, with everything that they started, the last ones first.
beside_stop() {
  local i still=
  for ((i = 0; i < ${#beside_pids[@]}; i++)); do
    if beside_runs "$i"; then still+=" ${beside_files[i]##*/}"; fi
  done
  # Some have ended although the script did not get to the end of all.
  ((${#beside_pids[@]} == 0)) || beside_show
  [[ -z $still ]] || echo "These did not end:$still" >&2
  for ((i = 0; i < ${#beside_pids[@]}; i++)); do
    if beside_runs "$i"; then
      beside_end "${beside_pids[i]}"
      wait "${beside_pids[i]}" 2>/dev/null || true
    fi
  done
}
beside_end() {
  local child
  for child in $(pgrep -P "$1"); do beside_end "$child"; done
  kill "$1" 2>/dev/null || true
}

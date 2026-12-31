# shellcheck shell=bash
# To source. Wait until COMMAND succeeds for a server that this shell started.
# If the server ends first, or takes too long, say so and show what it wrote.
# Usage: wait_ready NAME PID LOG COMMAND...
wait_ready() {
  local name=$1 pid=$2 log=$3 deadline=$((SECONDS + ${WAIT_READY_SECONDS:-45})) status=0
  shift 3
  # Look at the process first. Something else could answer in its place.
  while kill -0 "$pid" 2>/dev/null; do
    if "$@"; then return 0; fi
    if ((SECONDS >= deadline)); then
      echo "$name did not become ready. The end of its output:" >&2
      tail -n 20 "$log" >&2
      return 1
    fi
    sleep .2
  done
  wait "$pid" || status=$?
  echo "$name exited with status $status before it was ready. The end of its output:" >&2
  tail -n 20 "$log" >&2
  return 1
}

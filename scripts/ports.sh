# shellcheck shell=bash
# To source. Each run of a test script gets ports of its own, so that several
# checkouts on one machine can run them at the same time.

# Print a port on which nothing listens. It is below those that a system gives to
# outgoing connections: Linux refuses a listener on a port that such a connection
# had within the last minute.
free_port() {
  local port
  for _ in {1..50}; do
    port=$((20000 + (RANDOM * 32768 + RANDOM) % 12000))
    if ! (: <>"/dev/tcp/127.0.0.1/$port") 2>/dev/null; then
      echo "$port"
      return 0
    fi
  done
  echo "No free port between 20000 and 32000." >&2
  return 1
}

# Set port to one that no earlier call in this script has given. Programs that start at the
# same time would find the same free one.
new_ports=
new_port() {
  port=$(free_port) || return 1
  while [[ " $new_ports " == *" $port "* ]]; do port=$(free_port) || return 1; done
  new_ports+=" $port"
}

# Start the cluster in FOLDER and set postgres_port. If another program takes the
# port in the meantime, try the next one.
# Usage: start_postgres FOLDER LOG OPTIONS COMMAND... (what to put before pg_ctl)
start_postgres() {
  local folder=$1 log=$2 options=$3
  shift 3
  for _ in {1..5}; do
    postgres_port=$(free_port) || return 1
    : >"$log"
    if "$@" pg_ctl -D "$folder" -l "$log" -o "-h 127.0.0.1 -p $postgres_port $options" -w start; then
      return 0
    fi
    grep -q 'Address already in use' "$log" || break
  done
  tail -n 20 "$log" >&2
  return 1
}

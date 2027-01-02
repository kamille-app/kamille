#!/usr/bin/env bash
# Run one stored test as if it were another time, to see whether what it stores depends on
# the date or the hour.
# Usage: scripts/at-time.sh answers|connections|jobs NAME ['YYYY-MM-DD HH:MM:SS' in UTC]...
#   answers NAME      api/server/tests/direct/NAME_answers.rs
#   connections NAME  the tests in api/server/tests/connections/NAME.rs
#   jobs NAME         the line `jobs_of NAME` in scripts/queue-maintenance.sh
# Without a time it tries those below. It always begins with a run at the time of the machine,
# which also builds everything. TIMES_AT_ONCE says how many run beside each other, or 2.
#
# The clocks of PostgreSQL, the API and the test move together, and that of the machine
# stays. The database is filled three minutes earlier, and the test begins at the given time.
# What does not move:
# - the Redis and the Bun programs that the two scripts start. A Redis that the test starts
#   itself does move;
# - waits and time limits, which do not read the time of day;
# - the times of files.
# Only the beginning of the test is at the given second, and a later step comes as much later
# as it takes. So to have a certain step at second 59 of a minute, try some times before it.
set -euo pipefail
cd "$(dirname "$0")/.."
times=(
  '2027-02-10 14:00:00' # a Wednesday afternoon
  '2027-02-10 14:20:59' # the last second of a minute
  '2027-02-14 14:00:00' # a Sunday afternoon
  '2027-02-17 23:59:50' # just before midnight
  '2027-02-18 00:00:05' # and just after it
  '2027-04-30 12:00:00' # the last day of a month
  '2027-03-14 06:59:50' # New York loses an hour
  '2027-03-28 00:59:50' # Europe does
  '2027-10-31 00:59:50' # Europe gets it back
  '2027-11-07 05:59:50' # New York does
  '2027-12-31 12:00:00' # the last day of a year
)
usage() { sed -n '2,/^set /{/^set /d;s/^# \{0,1\}//;p;}' scripts/at-time.sh >&2; exit 2; }
run() {
  case $kind in
    answers | connections) api/parity/ci.sh "--$kind" "$name" ;;
    jobs) scripts/queue-maintenance.sh "$name" ;;
  esac
}

# One time, in a process of its own: --one FOLDER KIND NAME NUMBER TIME.
if [[ ${1:-} == --one ]]; then
  folder=$2 kind=$3 name=$4 time=$6 began=$SECONDS
  export PORT_SHARE=$5 TEST_CLOCK=$folder/$5
  second=$(python3 -c 'import datetime, sys
print(int(datetime.datetime.fromisoformat(sys.argv[1] + "+00:00").timestamp()))' "$time")
  mkdir "$TEST_CLOCK"
  head -c 8 /dev/zero >"$TEST_CLOCK/shift"
  # macOS takes the variable away from its own programs, such as the shell. So each wrapper
  # sets it last. `test` also starts only to list its tests.
  load=LD_PRELOAD
  [[ $(uname) != Darwin ]] || load=DYLD_INSERT_LIBRARIES
  cat >"$TEST_CLOCK/run" <<WRAPPER
#!/bin/bash
export AT_TIME_FILE='$TEST_CLOCK/shift' $load='$folder/at-time.so'
exec "\$@"
WRAPPER
  cat >"$TEST_CLOCK/postgres" <<WRAPPER
#!/bin/bash
AT_TIME_BEGINS=$((second - 180)) exec '$TEST_CLOCK/run' "\$(command -v postgres)" "\$@"
WRAPPER
  cat >"$TEST_CLOCK/test" <<WRAPPER
#!/bin/bash
[[ " \$* " == *' --list '* ]] || ! mkdir '$TEST_CLOCK/began' 2>/dev/null ||
  export AT_TIME_BEGINS=$second AT_TIME_TEST=1
exec '$TEST_CLOCK/run' "\$@"
WRAPPER
  cat >"$TEST_CLOCK/api" <<WRAPPER
#!/bin/bash
exec '$TEST_CLOCK/run' '$TEST_CLOCK/real-api' "\$@"
WRAPPER
  chmod +x "$TEST_CLOCK"/{run,postgres,test,api}
  host=$(rustc -vV | sed -n 's/^host: //p' | tr 'a-z-' 'A-Z_')
  export "CARGO_TARGET_${host}_RUNNER=$TEST_CLOCK/test"
  code=0
  run >"$TEST_CLOCK/log" 2>&1 || code=$?
  [[ -d $TEST_CLOCK/began ]] || code=1
  if ((code == 0)); then
    echo "$time passed in $((SECONDS - began)) s"
  else
    # From the start of the first test that failed, or only the last lines.
    awk '/^running / { start = NR } /^test result: FAILED/ && !from { from = start } { line[NR] = $0 }
      END { for (i = from ? from : NR - 40; i <= NR; i++) print line[i] }' "$TEST_CLOCK/log" >&2
    echo "$time FAILED, see above" >&2
    exit 1
  fi
  exit 0
fi

[[ $# -ge 2 && $1 =~ ^(answers|connections|jobs)$ ]] || usage
kind=$1 name=$2
shift 2
(($# == 0)) || times=("$@")
source scripts/at-exit.sh
folder=$(mktemp -d /tmp/at-time.XXXXXXXX)
cleanup() { rm -rf -- "$folder"; }
at_exit cleanup
cc -shared -fPIC -O1 -Wall -o "$folder/at-time.so" scripts/at-time.c
run >"$folder/log" 2>&1 || { cat "$folder/log"; echo "It fails at the time of the machine too." >&2; exit 1; }
echo "now passed in $SECONDS s, with the build"
export PORT_SHARES=${#times[@]}
for number in "${!times[@]}"; do printf '%s\0' "$number" "${times[number]}"; done |
  xargs -0 -n 2 -P "${TIMES_AT_ONCE:-2}" scripts/at-time.sh --one "$folder" "$kind" "$name" ||
  { echo "$name does not pass at every time." >&2; exit 1; }
echo "$name passed at ${#times[@]} other times, in $SECONDS s"
finished

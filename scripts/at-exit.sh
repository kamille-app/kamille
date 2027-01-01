# shellcheck shell=bash
# To source. Clean up when a script ends, and never call an interrupted run a success.
# Bash 3.2, which comes with macOS, tells a trap on EXIT that all is well after an unset
# variable, a syntax error or a missing file to source, and ends with 0. So a script says
# itself when it has done everything. Needs `set -e`. Works in a subshell too.
# Usage: at_exit COMMAND, then `finished` at the end and before each `exit 0`.
at_exit() {
  at_exit_command=$1 at_exit_finished=
  trap 'leave $?' EXIT
}
finished() { at_exit_finished=1; }
leave() {
  # Not in a condition, or a failing step of the command would not count.
  "$at_exit_command"
  if (($1 == 0)) && [[ -z $at_exit_finished ]]; then
    echo "${0##*/} stopped before its end." >&2
    exit 1
  fi
  exit "$1"
}

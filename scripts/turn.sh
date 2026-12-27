#!/usr/bin/env bash
# The heavy suites take turns on a computer that many checkouts share. Each suite is made to fill the
# processors, so several at once end later than one after the other, and tests that wait for something
# fail for want of a processor.
#
# As a program: scripts/turn.sh NAME COMMAND... waits for a turn and becomes the command.
# Sourced: `take_turn NAME` waits for a turn, which lasts until this shell ends, however it ends. Call it
# before the run has a lab, or what holds the turn looks like something the run left behind.
#
# FOLDBOTS_SUITES_AT_ONCE says how many go at once: one for each 16 processors if it is not set, and 0 for
# no turns. After FOLDBOTS_TURN_WAIT seconds (1800) a suite goes on without a turn, and says so. In CI,
# and where flock or a private runtime folder is missing, there are no turns.

# Takes the lock $1 for as long as this shell lives, and notes $2 beside it. Fails at once if another has it.
hold() {
  local taken=
  # flock keeps the lock and gives it to no child (-o). Its child ends within a second of this shell, so a
  # run that was killed gives its turn back. It is no child of this shell, whose `wait` would wait for it.
  # shellcheck disable=SC2016 # The inner shell expands them.
  read -r taken < <(
    flock -n -o "$1" bash -c 'echo "$1" >"$2"; echo taken; exec tail --pid="$3" -f /dev/null >/dev/null' \
      _ "$2, process $$, in $PWD" "$1.who" "$$" </dev/null 2>/dev/null &
  ) || true
  [ -n "$taken" ]
}

take_turn() {
  local name="$1" at_once="${FOLDBOTS_SUITES_AT_ONCE:-}" folder="${XDG_RUNTIME_DIR:-}" slot own='' told=''
  local deadline=$((SECONDS + ${FOLDBOTS_TURN_WAIT:-1800}))
  [ -z "${CI:-}" ] || return 0
  command -v flock >/dev/null && [ -d "$folder" ] && [ -O "$folder" ] && [ -w "$folder" ] || return 0
  [ -n "$at_once" ] || at_once=$((($(nproc) + 15) / 16))
  [ "$at_once" -gt 0 ] || return 0
  folder="$folder/foldbots-turns"
  mkdir -p "$folder" || return 0
  while :; do
    # First the suite's own: two runs of one suite never go together, since some take the other's lab for
    # something an earlier run left behind.
    if [ -n "$own" ] || hold "$folder/$name" "$name"; then
      own=1
      for ((slot = 1; slot <= at_once; slot++)); do
        ! hold "$folder/$slot" "$name" || return 0
      done
    fi
    if [ -z "$told" ]; then
      echo "== ${name} waits for its turn. The last to take one: $(cat "$folder"/[0-9]*.who 2>/dev/null | tr '\n' ';')" >&2
      told=1
    fi
    if [ "$SECONDS" -ge "$deadline" ]; then
      echo "== ${name} got no turn in ${FOLDBOTS_TURN_WAIT:-1800} s and goes on without one" >&2
      return 0
    fi
    sleep 1
  done
}

if [ "${BASH_SOURCE[0]}" = "$0" ]; then
  set -euo pipefail
  [ "$#" -ge 2 ] || { echo "usage: scripts/turn.sh NAME COMMAND..." >&2; exit 2; }
  take_turn "$1"
  shift
  exec "$@"
fi

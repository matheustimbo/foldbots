#!/usr/bin/env bash
# The cases of scripts/turn.sh. They take a few seconds.
# shellcheck disable=SC2016 # The inner shells expand what is in single quotes.
set -euo pipefail
cd "$(dirname "$0")"
command -v flock >/dev/null || {
  echo "SKIPPED turn-check: there is no flock here, and so there are no turns. On Debian or Ubuntu: apt-get install util-linux" >&2
  [ -z "${CI:-}" ] || exit 1
  exit 0
}

lab="$(mktemp -d)"
trap 'rm -rf "$lab"' EXIT
export XDG_RUNTIME_DIR="$lab" FOLDBOTS_SUITES_AT_ONCE=1
unset CI FOLDBOTS_TURN_WAIT
failed=0
say() { if [ "$2" = "$3" ]; then echo "ok   $1"; else echo "FAIL $1: '$3', not '$2'" >&2; failed=1; fi; }
until_there() { for _ in $(seq 100); do [ ! -e "$1" ] || return 0; sleep 0.05; done; return 1; }

# Each notes when it begins and ends: with one turn no two overlap.
for n in 1 2 3; do
  ./turn.sh "suite $n" bash -c 'echo begin >>"$1"; sleep 0.3; echo end >>"$1"' _ "$lab/order" 2>/dev/null &
done
wait
say "one at a time" "begin end begin end begin end " "$(tr '\n' ' ' <"$lab/order")"

./turn.sh first bash -c 'touch "$1"; exec sleep 30' _ "$lab/up" &
first=$!
until_there "$lab/up"
say "a second turn is had at once where two are allowed" went "$(FOLDBOTS_SUITES_AT_ONCE=2 FOLDBOTS_TURN_WAIT=0 ./turn.sh second echo went 2>&1)"
said="$(FOLDBOTS_TURN_WAIT=0 ./turn.sh second echo went 2>&1)"
say "who waits is told for whom, and goes on in the end" "yes" \
  "$([[ "$said" = *"one: first, process ${first}, "*"without one"*went ]] && echo yes || echo "$said")"
say "no turns in CI" went "$(CI=true ./turn.sh second echo went 2>&1)"

say "two runs of one suite never go together" "yes" \
  "$([[ "$(FOLDBOTS_SUITES_AT_ONCE=2 FOLDBOTS_TURN_WAIT=0 ./turn.sh first echo went 2>&1)" = *"without one"*went ]] && echo yes)"

kill -KILL "$first"
wait "$first" 2>/dev/null || true
say "a killed run gives its turn back" went "$(FOLDBOTS_TURN_WAIT=8 ./turn.sh third echo went 2>/dev/null)"
say "the command's status is the script's" 7 "$(./turn.sh third bash -c 'exit 7' 2>/dev/null; echo $?)"

# As the suites use it: a bare `wait` must not wait for what holds the turn.
say "a script that waits for all its children ends" "done" "$(timeout 10 bash -c 'set -euo pipefail; source ./turn.sh; take_turn sourced; sleep 0.1 & wait; echo done' 2>/dev/null)"
exit "$failed"

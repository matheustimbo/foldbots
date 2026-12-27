#!/usr/bin/env bash
# Runs every test of the central service, those `mise run check` leaves out included: the ones
# that need Node, and the ones that start hundreds of processes to kill. Every store and every
# process lives under one fresh directory, which the tests take as their temporary folder. When
# the script ends, by success, failure, Ctrl-C, or SIGTERM, it stops every process that names that
# directory and removes it. A run that ended on its own and still left a process or a file fails.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# shellcheck source=scripts/leftovers.sh
source scripts/leftovers.sh
# shellcheck source=scripts/turn.sh
source scripts/turn.sh

fail() {
  echo "$1" >&2
  exit 1
}

# It reads /proc and uses GNU find: on another system it would build for minutes and then fail.
[ "$(uname -s)" = Linux ] || [ -n "${FOLDBOTS_NOT_LINUX:-}" ] ||
  fail "central runs whole on Linux alone. Run it there or leave it to CI, or see how far it gets here: FOLDBOTS_NOT_LINUX=1 mise run central"

command -v node >/dev/null || fail "the central service's tests need Node. Run them with: mise run central"

# The suite must not pass by running nothing: it lists at least this many tests.
MIN_TESTS=597

# SQLite counts the memory of its whole process under one lock, which every allocation of every store
# takes. The program holds one store. The tests hold dozens at once in one process, and on many cores
# they did little but wait for that lock: 234 s with failures by time, and 65 s without the count.
export LIBSQLITE3_FLAGS="${LIBSQLITE3_FLAGS:-} -DSQLITE_DEFAULT_MEMSTATUS=0"

# All of it takes a turn among the heavy suites of this computer. Named tests are a quick look, and take none.
[ "$#" -gt 0 ] || take_turn central
cargo test -q -p central --no-run
LAB="$(mktemp -d "${TMPDIR:-/tmp}/foldbots-central.XXXXXX")"
OUT="$(mktemp "${TMPDIR:-/tmp}/foldbots-central-out.XXXXXX")"
export TMPDIR="$LAB"
guard central

listed="$(cargo test -q -p central -- --include-ignored --list | grep -c ': test$' || true)"
[ "$listed" -ge "$MIN_TESTS" ] ||
  fail "the central suite lists ${listed} tests, fewer than the ${MIN_TESTS} it must hold"

# In the background, so `wait` returns as soon as a signal arrives and the trap runs at once.
# `--nocapture` prints the counts the tests report: sequences, refused frames, kill points.
cargo test -p central -- --include-ignored --nocapture "$@" >"$OUT" 2>&1 &
cargo_pid=$!
tail -n +1 -f --pid="$cargo_pid" "$OUT" &
status=0
wait "$cargo_pid" || status=$?
cargo_pid=
wait
[ "$status" -eq 0 ] || exit "$status"
ran="$(sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' "$OUT" | awk '{ n += $1 } END { print n + 0 }')"
if [ "$#" -eq 0 ]; then
  [ "$ran" -eq "$listed" ] || fail "the central suite ran ${ran} of its ${listed} tests"
else
  [ "$ran" -ge 1 ] || fail "no test of the central service matched: $*"
fi

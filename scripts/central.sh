#!/usr/bin/env bash
# shellcheck disable=SC2329 # The cleanup functions run from the EXIT trap, which shellcheck does not follow.
# Runs every test of the central service, those `mise run check` leaves out included: the ones
# that need Node, and the ones that start hundreds of processes to kill. Every store and every
# process lives under one fresh directory, which the tests take as their temporary folder. When
# the script ends, by success, failure, Ctrl-C, or SIGTERM, it stops every process that names that
# directory and removes it. A run that ended on its own and still left a process or a file fails.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

fail() {
  echo "$1" >&2
  exit 1
}

command -v node >/dev/null || fail "the central service's tests need Node. Run them with: mise run central"

lab_processes() {
  local dir
  for dir in /proc/[0-9]*; do
    if grep -qaF "${LAB}/" "$dir/cmdline" 2>/dev/null; then
      echo "${dir#/proc/}"
    fi
  done
}

report_leftovers() {
  local found=0 pid files=
  for pid in $(lab_processes); do
    echo "leftover process ${pid}: $(tr '\0\n' '  ' <"/proc/${pid}/cmdline" 2>/dev/null | cut -c1-160)" >&2
    found=1
  done
  [ -d "$LAB" ] && files="$(find "$LAB" -mindepth 1 -maxdepth 1 -printf '%f\n' | sort | tr '\n' ' ')"
  if [ -n "$files" ]; then
    echo "leftover files in ${LAB}: ${files}" >&2
    found=1
  fi
  return "$found"
}

cargo_pid=
interrupted=
on_exit() {
  local code=$? pids
  trap - EXIT INT TERM
  if [ -n "$cargo_pid" ]; then
    pkill -KILL -P "$cargo_pid" 2>/dev/null || true
    kill -KILL "$cargo_pid" 2>/dev/null || true
    wait "$cargo_pid" 2>/dev/null || true
  fi
  if [ -n "$interrupted" ]; then
    echo "interrupted by SIG${interrupted}. Cleaning up the lab." >&2
  elif report_leftovers; then
    echo "central run left nothing behind (${LAB})"
  else
    echo "central run left something behind. Cleaned it up; the run fails." >&2
    [ "$code" -ne 0 ] || code=1
  fi
  for _ in 1 2 3; do
    pids="$(lab_processes)"
    [ -n "$pids" ] || break
    # shellcheck disable=SC2086 # $pids is PIDs, one per word.
    kill -KILL $pids 2>/dev/null || true
    sleep 0.2
  done
  rm -rf "$LAB" "$OUT"
  exit "$code"
}

# The suite must not pass by running nothing: it lists at least this many tests.
MIN_TESTS=234

cargo test -q -p central --no-run
LAB="$(mktemp -d "${TMPDIR:-/tmp}/foldbots-central.XXXXXX")"
OUT="$(mktemp "${TMPDIR:-/tmp}/foldbots-central-out.XXXXXX")"
export TMPDIR="$LAB"
trap on_exit EXIT
trap 'interrupted=INT; exit 130' INT
trap 'interrupted=TERM; exit 143' TERM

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

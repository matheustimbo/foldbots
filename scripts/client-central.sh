#!/usr/bin/env bash
# shellcheck disable=SC2329 # The cleanup function runs from the EXIT trap, which shellcheck does not follow.
# The client in pure Dart and the central service together: builds the service, then runs
# packages/foldbots_client/central against it. The stores and every process live under one fresh
# directory. When the script ends, by success, failure, Ctrl-C or SIGTERM, it stops every process
# that names that directory and removes it. A run that ended on its own and still left a process
# fails.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
command -v dart >/dev/null || {
  echo "this needs dart. Run it with: mise run client-central" >&2
  exit 1
}

cargo build -q -p central --bin foldbots-central
target="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
LAB="$(mktemp -d "${TMPDIR:-/tmp}/foldbots-client-central.XXXXXX")"

# The name comes on stdin, or the grep would find itself. See web-central.sh.
# shellcheck disable=SC2062 # The paths are files to read, not the pattern.
lab_processes() {
  { grep -laF -f - /proc/[0-9]*/cmdline 2>/dev/null <<<"$LAB" || true; } | cut -d/ -f3 | sort -un
}

tests=
on_exit() {
  local code=$? pids
  trap - EXIT INT TERM
  if [ -n "$tests" ]; then
    kill -TERM "$tests" 2>/dev/null || true
    wait "$tests" 2>/dev/null || true
  fi
  pids="$(lab_processes)"
  if [ -n "$pids" ]; then
    # shellcheck disable=SC2086 # $pids is PIDs, one per word.
    kill -KILL $pids 2>/dev/null || true
    echo "client-central left processes behind: ${pids//$'\n'/ }. Stopped them." >&2
    [ "$code" -ne 0 ] || code=1
  fi
  rm -rf "$LAB"
  exit "$code"
}
trap on_exit EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

cd packages/foldbots_client
dart pub get
# In the background, so `wait` returns as soon as a signal arrives and the trap runs at once.
FOLDBOTS_CENTRAL_BIN="${target}/debug/foldbots-central" FOLDBOTS_LAB="$LAB" \
  dart test central/central_test.dart "$@" &
tests=$!
status=0
wait "$tests" || status=$?
tests=
exit "$status"

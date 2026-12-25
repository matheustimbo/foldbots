# shellcheck shell=bash
# Runs the stages of a check that do not need each other at once. Each one's output is kept, and printed
# whole when all have ended, in the order they were given: a failure reads as it did one after the other.
# Every stage runs to its end, so one run says all that is wrong.
#
#   source scripts/at-once.sh
#   at_once "unit tests" pnpm test
#   at_once "build" build_and_weigh     # a function will do; `set -e` holds in it
#   all_ended                           # fails when a stage failed
#
# At most FOLDBOTS_AT_ONCE stages run at a time, 4 unless it is set. With 1 they run one after the other.
# Ctrl-C or SIGTERM ends what each stage started too.

at_once_logs="$(mktemp -d "${TMPDIR:-/tmp}/foldbots-at-once.XXXXXX")"
at_once_names=()
at_once_pids=()
at_once_most="${FOLDBOTS_AT_ONCE:-4}"
[ "$at_once_most" -ge 1 ] || at_once_most=1
# Bash 3.2, which macOS has, gives a trap on EXIT the status 0 when an unset variable ended the script. So an
# end with 0 counts only where the last line was reached: `all_ended` for the script, `ok` for a stage.
at_once_done=

# Each stage leads a process group of its own, which is how all it started can be told to end.
at_once_end() {
  local code=$? pid
  trap - EXIT INT TERM
  [ "$code" -ne 0 ] || [ -n "$at_once_done" ] || code=1
  for pid in $(jobs -rp); do kill -TERM -- "-$pid" 2>/dev/null || true; done
  wait 2>/dev/null || true
  rm -rf "$at_once_logs"
  exit "$code"
}
trap at_once_end EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

at_once() {
  local name="$1" log="$at_once_logs/${#at_once_pids[@]}"
  shift
  while [ "$(jobs -rp | wc -l)" -ge "$at_once_most" ]; do sleep 0.1; done
  set -m
  (
    trap - EXIT INT TERM
    SECONDS=0
    ok=
    trap 'echo "$SECONDS" >"$log.seconds"; [ -n "$ok" ] || exit 1' EXIT
    "$@"
    ok=1
  ) >"$log" 2>&1 </dev/null &
  set +m
  at_once_names+=("$name")
  at_once_pids+=("$!")
}

all_ended() {
  local i status failed=()
  for i in "${!at_once_pids[@]}"; do
    status=0
    wait "${at_once_pids[$i]}" || status=$?
    echo "== ${at_once_names[$i]} ($(cat "$at_once_logs/$i.seconds" 2>/dev/null || echo '?') s)"
    cat "$at_once_logs/$i"
    [ "$status" -eq 0 ] || failed+=("${at_once_names[$i]} (exit $status)")
  done
  at_once_names=()
  at_once_pids=()
  at_once_done=1
  [ "${#failed[@]}" -eq 0 ] || {
    printf 'FAIL %s\n' "${failed[@]}" >&2
    return 1
  }
}

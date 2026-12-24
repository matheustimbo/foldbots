# shellcheck shell=bash
# shellcheck disable=SC2034,SC2329 # What sources this sets and calls what it needs.
# What the scripts that run a suite in a lab share: the end of the run. By success, failure, Ctrl-C
# or SIGTERM, it stops the tests, looks once for what the run left, says it, and cleans it up. A
# run that ended on its own and still left something fails.
#
# What it looks at:
# - every process that names the lab's folder, or the folder of the run's binaries, on its command
#   line or in its environment;
# - every mount under the lab, in any mount namespace this user can read;
# - every entry of the lab's folder.
#
# A process or a mount may take a moment to end after the tests do, so it looks again until there
# is none or SETTLE seconds went by. One look is one grep over /proc for the processes and one for
# the mounts. A grep for each process took 10 to 38 s for one look, with 1,800 processes on a
# loaded machine. These two take under half a second there.
#
# Source it, set LAB, a fresh folder of the run's own, and call `guard NAME`. Set cargo_pid while
# the tests run in the background. OUT, a file, and BIN, a folder, are removed at the end too.

LAB=
OUT=
BIN=
SETTLE=10
cargo_pid=
interrupted=
left_processes=
left_mounts=

# The PID of every process that names one of the lines of $1. The lines go on standard input, or
# the grep would find itself.
naming() {
  { grep -laF -f - /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null <<<"$1" || true; } |
    cut -d/ -f3 | sort -un
}

# Every mount below the folder $1, the deepest first.
mounts_below() {
  { grep -haF -f - /proc/[0-9]*/mountinfo 2>/dev/null <<<"$1/" || true; } |
    awk -v root="$1/" 'index($5, root) == 1 { print $5 }' | sort -ru
}

# The command line of process $1, cut short.
command_line() {
  { tr '\0\n' '  ' <"/proc/$1/cmdline" | cut -c1-160; } 2>/dev/null || true
}

# What an earlier run left whose lab's path holds $1 and the six characters mktemp gives it. $1 alone
# is in the path of a source file too, as src/bin/foldbots-node.rs, which any checkout may be
# compiling. The expression goes on standard input, as in `naming`.
earlier() {
  local pid
  for pid in $({ LC_ALL=C grep -laE -f - /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null \
    <<<"${1//./[.]}[A-Za-z0-9]{6}" || true; } | cut -d/ -f3 | sort -un); do
    echo "process ${pid}: $(command_line "$pid")"
  done
}

look() {
  left_processes="$(naming "${LAB}${BIN:+$'\n'${BIN}}")"
  left_mounts="$(mounts_below "$LAB")"
}

# Looks until nothing is left, for SETTLE seconds at most.
settle() {
  local deadline=$((SECONDS + SETTLE))
  look
  while [ -n "${left_processes}${left_mounts}" ] && [ "$SECONDS" -lt "$deadline" ]; do
    sleep 0.2
    look
  done
}

# Says what the last look found, and what the lab's folder holds. Fails if that is anything.
report_leftovers() {
  local found=0 pid mount files=
  for pid in $left_processes; do
    echo "leftover process ${pid}: $(command_line "$pid")" >&2
    found=1
  done
  for mount in $left_mounts; do
    echo "leftover mount ${mount}" >&2
    found=1
  done
  [ -d "$LAB" ] && files="$(find "$LAB" -mindepth 1 -maxdepth 1 -printf '%f\n' | sort | tr '\n' ' ')"
  if [ -n "$files" ]; then
    echo "leftover files in ${LAB}: ${files}" >&2
    found=1
  fi
  return "$found"
}

# Unmounts, stops and removes what the last look found. SIGHUP first: an AppImage's mount helpers
# leave on it once their mount is gone. It never fails: who calls it looks again.
clean_lab() {
  local mount
  # shellcheck disable=SC2086 # $left_processes is PIDs, one per word.
  for _ in 1 2 3; do
    [ -n "${left_processes}${left_mounts}" ] || break
    for mount in $left_mounts; do fusermount3 -uz "$mount" 2>/dev/null || true; done
    [ -z "$left_processes" ] || kill -HUP $left_processes 2>/dev/null || true
    sleep 0.3
    look
    [ -z "$left_processes" ] || kill -KILL $left_processes 2>/dev/null || true
    sleep 0.3
    look
  done
  # A test may leave a folder closed to all. This follows no link.
  chmod -R u+rwX "$LAB" 2>/dev/null || true
  rm -rf "$LAB" "$OUT" "$BIN" || true
  look
}

stop_tests() {
  [ -n "$cargo_pid" ] || return 0
  pkill -KILL -P "$cargo_pid" 2>/dev/null || true
  kill -KILL "$cargo_pid" 2>/dev/null || true
  wait "$cargo_pid" 2>/dev/null || true
  cargo_pid=
}

on_exit() {
  local code=$?
  trap - EXIT INT TERM
  # What this starts from here on is not the run's, and must not look like it.
  export -n TMPDIR T3_LAB_ROOT FOLDBOTS_GITFILTER_LAB FOLDBOTS_GITFILTER_BIN FOLDBOTS_JAIL_ENTRY FOLDBOTS_LAUNCH_BIN
  stop_tests
  settle
  if [ -n "$interrupted" ]; then
    echo "interrupted by SIG${interrupted}. Cleaning up the lab." >&2
    report_leftovers || true
  elif report_leftovers; then
    echo "${NAME} run left nothing behind (${LAB})"
  else
    echo "${NAME} run left something behind. Cleaned it up; the run fails." >&2
    [ "$code" -ne 0 ] || code=1
  fi
  clean_lab
  if [ -e "$LAB" ] || [ -n "${left_processes}${left_mounts}" ]; then
    echo "could not clean ${LAB}:" >&2
    report_leftovers || true
    [ "$code" -ne 0 ] || code=1
  fi
  exit "$code"
}

# From here on, the end of the script is the end of the run $1 names.
guard() {
  NAME="$1"
  trap on_exit EXIT
  trap 'interrupted=INT; exit 130' INT
  trap 'interrupted=TERM; exit 143' TERM
}

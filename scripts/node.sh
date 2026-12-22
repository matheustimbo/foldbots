#!/usr/bin/env bash
# shellcheck disable=SC2329 # The cleanup functions run from the EXIT trap, which shellcheck does not follow.
# Runs the node service's end-to-end tests: the real service with two bots at once, each with a
# real .git filter, a real jail and a real exit, hostile providers inside, and the host judging
# from outside. Every node lab lives under one fresh directory,
# which the tests take as their temporary folder. When the script ends, by success, failure,
# Ctrl-C, or SIGTERM, it stops every process that names that directory and removes it. A run that
# ended on its own and still left a process, a mount or a file fails. So does a run that starts
# while an earlier one left something.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

fail() {
  echo "$1" >&2
  exit 1
}

# What the tests need. Each missing piece stops the run with the command that fixes it.
[ -c /dev/fuse ] && [ -r /dev/fuse ] && [ -w /dev/fuse ] ||
  fail "the node tests need /dev/fuse, readable and writable. On Debian or Ubuntu: sudo apt-get install fuse3 && sudo modprobe fuse"
# The launcher runs the first fusermount3 in its default search path (`DEFAULT_PATH` in
# crates/launch/src/tools.rs), whatever the caller's PATH holds: the checks judge that one.
search=/usr/local/bin:/usr/bin:/bin
helper="$(PATH="$search" command -v fusermount3)" ||
  fail "the node tests need fusermount3 in ${search}. On Debian or Ubuntu: sudo apt-get install fuse3"
[ -u "$helper" ] || [ "$(id -u)" = 0 ] ||
  fail "${helper} is not set-user-ID root, so the host-side controls cannot mount. Fix: sudo chmod u+s ${helper}"
version="$("$helper" -V | sed -n 's/.*version: *\([0-9]*\)\.\([0-9]*\).*/\1 \2/p')"
read -r major minor <<<"${version:-0 0}"
if [ "$major" -lt 3 ] || { [ "$major" -eq 3 ] && [ "$minor" -lt 15 ]; }; then
  fail "the filter needs fusermount3 3.15 or later, and ${helper} is ${major}.${minor}. Install libfuse 3.15 or later (the CI job builds it from source)."
fi
[ -x /usr/bin/bwrap ] || fail "the node tests need bubblewrap at /usr/bin/bwrap. On Debian or Ubuntu: sudo apt-get install bubblewrap"
for tool in git unshare mount sha1sum tr ls; do
  command -v "$tool" >/dev/null || fail "the node tests need ${tool}. On Debian or Ubuntu: sudo apt-get install git util-linux coreutils"
done
# The jail's probe lab, which this suite reuses.
[ -x /usr/bin/keyctl ] || fail "the node tests need /usr/bin/keyctl. On Debian or Ubuntu: sudo apt-get install keyutils"
for tool in ipcmk ipcs ipcrm kill; do
  [ -x "/usr/bin/${tool}" ] || fail "the node tests need /usr/bin/${tool}. On Debian or Ubuntu: sudo apt-get install util-linux"
done
unshare -Urm true 2>/dev/null ||
  fail "the node tests need unprivileged user namespaces. On Ubuntu: sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0"
[ -r /proc/self/mountinfo ] || fail "the node tests need /proc"

# Labs of earlier runs: their processes, and their mounts in any mount namespace this user sees.
stale() {
  local dir
  for dir in /proc/[0-9]*; do
    if grep -qaF "/foldbots-node." "$dir/cmdline" 2>/dev/null || grep -qaF "/foldbots-node." "$dir/environ" 2>/dev/null; then
      echo "process ${dir#/proc/}: $(tr '\0' ' ' <"$dir/cmdline" | cut -c1-160)"
    fi
  done
}
leftover="$(stale)"
[ -z "$leftover" ] || fail "an earlier run left this behind. Stop it first (kill PID):
${leftover}"

# A process of a lab names it on its command line or, where the launcher keeps paths off the
# command line, in its environment (the tests put a folder of the lab in PATH).
lab_processes() {
  local dir
  for dir in /proc/[0-9]*; do
    if grep -qaF "${LAB}/" "$dir/cmdline" 2>/dev/null || grep -qaF "${LAB}/" "$dir/environ" 2>/dev/null; then
      echo "${dir#/proc/}"
    fi
  done
}

# Mounts under the lab in any mount namespace: the launcher's own are private to theirs.
lab_mounts() {
  local dir
  for dir in /proc/[0-9]*; do
    awk -v root="${LAB}/" 'index($5, root) == 1 { print $5 }' "$dir/mountinfo" 2>/dev/null || true
  done | sort -u
}

report_leftovers() {
  local found=0 pid mount files=
  for pid in $(lab_processes); do
    echo "leftover process ${pid}: $(tr '\0\n' '  ' <"/proc/${pid}/cmdline" 2>/dev/null | cut -c1-160)" >&2
    found=1
  done
  for mount in $(lab_mounts); do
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

clean_lab() {
  local pids mount
  # shellcheck disable=SC2086 # $pids is PIDs, one per word.
  for _ in 1 2 3; do
    for mount in $(lab_mounts); do fusermount3 -uz "$mount" 2>/dev/null || true; done
    pids="$(lab_processes)"
    [ -n "$pids" ] || [ -n "$(lab_mounts)" ] || break
    [ -z "$pids" ] || kill -KILL $pids 2>/dev/null || true
    sleep 0.3
  done
  rm -rf "$LAB" || true
}

cargo_pid=
stop_tests() {
  [ -n "$cargo_pid" ] || return 0
  pkill -KILL -P "$cargo_pid" 2>/dev/null || true
  kill -KILL "$cargo_pid" 2>/dev/null || true
  wait "$cargo_pid" 2>/dev/null || true
  cargo_pid=
}

interrupted=
on_exit() {
  local code=$?
  trap - EXIT INT TERM
  stop_tests
  for _ in $(seq 50); do
    [ -z "$(lab_processes)" ] && [ -z "$(lab_mounts)" ] && break
    sleep 0.1
  done
  if [ -n "$interrupted" ]; then
    echo "interrupted by SIG${interrupted}. Cleaning up the lab." >&2
    report_leftovers || true
  elif report_leftovers; then
    echo "node run left nothing behind (${LAB})"
  else
    echo "node run left something behind. Cleaned it up; the run fails." >&2
    [ "$code" -ne 0 ] || code=1
  fi
  clean_lab
  rm -f "$OUT"
  [ -z "${BIN:-}" ] || rm -rf "$BIN"
  if [ -e "$LAB" ] || [ -n "$(lab_processes)" ] || [ -n "$(lab_mounts)" ]; then
    echo "could not clean ${LAB}:" >&2
    report_leftovers || true
    [ "$code" -ne 0 ] || code=1
  fi
  exit "$code"
}

# The suite must not pass by running nothing: it lists at least this many tests.
MIN_TESTS=4

cargo build -q -p gitfilter --bin foldbots-gitfilter -p jail --bin jail-entry -p launch --bin foldbots-launch
target="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"

# FOLDBOTS_NODE_TMP names another parent for the lab; the jail's probe labs stay in /tmp.
parent="${FOLDBOTS_NODE_TMP:-/tmp}"
LAB="$(mktemp -d "${parent}/foldbots-node.XXXXXX")"
OUT="$(mktemp "${parent}/foldbots-node-out.XXXXXX")"
export TMPDIR="$LAB"
trap on_exit EXIT
trap 'interrupted=INT; exit 130' INT
trap 'interrupted=TERM; exit 143' TERM

# Cargo gives each binary a second name in target/debug/deps, a hard link, and the launcher
# refuses a tool of its user's with another name: the tests run copies, one name each.
BIN="$(mktemp -d "${parent}/foldbots-node-bin.XXXXXX")"
cp "${target}/debug/foldbots-gitfilter" "${target}/debug/jail-entry" "${target}/debug/foldbots-launch" "$BIN/"
export FOLDBOTS_GITFILTER_BIN="${BIN}/foldbots-gitfilter"
export FOLDBOTS_JAIL_ENTRY="${BIN}/jail-entry"
export FOLDBOTS_LAUNCH_BIN="${BIN}/foldbots-launch"

listed="$(cargo test -q -p service --test e2e -- --ignored --list | grep -c ': test$' || true)"
[ "$listed" -ge "$MIN_TESTS" ] ||
  fail "the node suite lists ${listed} tests, fewer than the ${MIN_TESTS} it must hold"

# In the background, so `wait` returns as soon as a signal arrives and the trap runs at once.
cargo test -p service --test e2e -- --ignored "$@" >"$OUT" 2>&1 &
cargo_pid=$!
tail -n +1 -f --pid="$cargo_pid" "$OUT" &
status=0
wait "$cargo_pid" || status=$?
cargo_pid=
wait
[ "$status" -eq 0 ] || exit "$status"
ran="$(sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' "$OUT" | tail -n 1)"
if [ "$#" -eq 0 ]; then
  [ "${ran:-0}" -eq "$listed" ] || fail "the node suite ran ${ran:-0} of its ${listed} tests"
else
  [ "${ran:-0}" -ge 1 ] || fail "no node test matched: $*"
fi

#!/usr/bin/env bash
# shellcheck disable=SC2329 # The cleanup functions run from the EXIT trap, which shellcheck does not follow.
# Runs the .git filter's tests that mount a real FUSE filesystem and judge from the host.
# Every lab lives under one fresh directory. When the script ends, by success, failure, Ctrl-C,
# or SIGTERM, it stops every process that names that directory, unmounts what is mounted under it,
# and removes it. A run that ended on its own and still left something fails. So does a run that
# starts while an earlier one left something.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

fail() {
  echo "$1" >&2
  exit 1
}

# What the tests need. Each missing piece stops the run with the command that fixes it.
[ -c /dev/fuse ] && [ -r /dev/fuse ] && [ -w /dev/fuse ] ||
  fail "the gitfilter tests need /dev/fuse, readable and writable. On Debian or Ubuntu: sudo apt-get install fuse3 && sudo modprobe fuse"
command -v fusermount3 >/dev/null ||
  fail "the gitfilter tests need fusermount3. On Debian or Ubuntu: sudo apt-get install fuse3"
helper="$(command -v fusermount3)"
[ -u "$helper" ] || [ "$(id -u)" = 0 ] ||
  fail "${helper} is not set-user-ID root, so it cannot mount for this user. Fix: sudo chmod u+s ${helper}"
version="$(fusermount3 -V | sed -n 's/.*version: *\([0-9]*\)\.\([0-9]*\).*/\1 \2/p')"
read -r major minor <<<"${version:-0 0}"
if [ "$major" -lt 3 ] || { [ "$major" -eq 3 ] && [ "$minor" -lt 15 ]; }; then
  fail "the filter needs fusermount3 3.15 or later: older helpers leave an auto_unmount mount behind after a kill, and ${helper} is ${major}.${minor}. Install libfuse 3.15 or later (the CI job builds it from source)."
fi
for tool in git unshare chattr pkill; do
  command -v "$tool" >/dev/null || fail "the gitfilter tests need ${tool}. On Debian or Ubuntu: sudo apt-get install git util-linux e2fsprogs procps"
done
unshare -Ur true 2>/dev/null ||
  fail "the gitfilter tests need unprivileged user namespaces. On Ubuntu: sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0"
[ -r /proc/self/mountinfo ] || fail "the gitfilter tests need /proc"

# Labs of earlier runs: their processes and mounts.
stale() {
  local dir
  for dir in /proc/[0-9]*; do
    if grep -qaF "/foldbots-gitfilter." "$dir/cmdline" 2>/dev/null; then
      echo "process ${dir#/proc/}: $(tr '\0' ' ' <"$dir/cmdline" | cut -c1-160)"
    fi
  done
  awk '$9 == "fuse.foldbots-gitfilter" { print "mount " $5 }' /proc/self/mountinfo
}
leftover="$(stale)"
[ -z "$leftover" ] || fail "an earlier run left this behind. Stop it first (fusermount3 -uz MOUNT, kill PID):
${leftover}"

lab_processes() {
  local dir
  for dir in /proc/[0-9]*; do
    if grep -qaF "${LAB}/" "$dir/cmdline" 2>/dev/null; then
      echo "${dir#/proc/}"
    fi
  done
}

lab_mounts() {
  awk -v root="${LAB}/" 'index($5, root) == 1 { print $5 }' /proc/self/mountinfo | sort -r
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
  # A killed daemon's mount goes away when its helper notices; give it a moment.
  for _ in $(seq 50); do
    [ -z "$(lab_processes)" ] && [ -z "$(lab_mounts)" ] && break
    sleep 0.1
  done
  if [ -n "$interrupted" ]; then
    echo "interrupted by SIG${interrupted}. Cleaning up the lab." >&2
    report_leftovers || true
  elif report_leftovers; then
    echo "gitfilter run left nothing behind (${LAB})"
  else
    echo "gitfilter run left something behind. Cleaned it up; the run fails." >&2
    [ "$code" -ne 0 ] || code=1
  fi
  clean_lab
  if [ -e "$LAB" ] || [ -n "$(lab_processes)" ] || [ -n "$(lab_mounts)" ]; then
    echo "could not clean ${LAB}:" >&2
    report_leftovers || true
    [ "$code" -ne 0 ] || code=1
  fi
  exit "$code"
}

LAB="$(mktemp -d /tmp/foldbots-gitfilter.XXXXXX)"
export FOLDBOTS_GITFILTER_LAB="$LAB"
trap on_exit EXIT
trap 'interrupted=INT; exit 130' INT
trap 'interrupted=TERM; exit 143' TERM

# In the background, so `wait` returns as soon as a signal arrives and the trap runs at once.
cargo test -p gitfilter --test mount -- --ignored "$@" &
cargo_pid=$!
status=0
wait "$cargo_pid" || status=$?
cargo_pid=
exit "$status"

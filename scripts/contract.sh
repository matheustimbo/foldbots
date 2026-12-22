#!/usr/bin/env bash
# shellcheck disable=SC2329 # The cleanup functions run from the EXIT trap, which shellcheck does not follow.
# Runs the adapter's contract tests against real T3 Code servers.
# T3_BINS is a comma-separated list of label=path. By default it is the pinned stable
# binary from .cache/ and the `t3` found in PATH.
# Every lab lives under one fresh directory. When the script ends, by success, failure, Ctrl-C,
# or SIGTERM, it stops every process that names that directory, unmounts what is mounted under it,
# and removes it. A run that ended on its own and still left something fails.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

# The lab signals process groups with /usr/bin/kill, its provider stand-in runs /usr/bin/tail, this
# script calls pkill from PATH, and the guard and cleanup read /proc. Without them cleanup fails
# quietly and a test fails late with a leftover, so stop here and say what is missing.
for tool in /usr/bin/kill /usr/bin/tail pkill; do
  command -v "$tool" >/dev/null || { echo "the contract lab needs ${tool}. On Debian or Ubuntu: apt-get install procps coreutils" >&2; exit 1; }
done
if ! [ -r /proc/mounts ] || ! grep -qa 'PATH=' /proc/self/environ; then
  echo "the contract lab needs /proc with readable mounts and process environments" >&2
  exit 1
fi

# Two bots run confined on the real engine: the launcher, its filter and its jail.
if ! [ -r /dev/fuse ] || ! [ -w /dev/fuse ]; then
  echo "the contract lab needs /dev/fuse, readable and writable. On Debian or Ubuntu: apt-get install fuse3 && modprobe fuse" >&2
  exit 1
fi
for tool in /usr/bin/bwrap /usr/bin/curl /usr/bin/git fusermount3; do
  command -v "$tool" >/dev/null || { echo "the contract lab needs ${tool}. On Debian or Ubuntu: apt-get install bubblewrap curl git fuse3" >&2; exit 1; }
done
unshare -Urm true 2>/dev/null || {
  echo "the contract lab needs unprivileged user namespaces. On Ubuntu: sysctl kernel.apparmor_restrict_unprivileged_userns=0" >&2
  exit 1
}

if [ -z "${T3_BINS:-}" ]; then
  stable="$(scripts/fetch-t3.sh)"
  T3_BINS="stable=${stable}"
  if installed="$(command -v t3)"; then
    T3_BINS="${T3_BINS},installed=${installed}"
  else
    echo "no \`t3\` in PATH. Running against the stable binary only." >&2
  fi
fi
export T3_BINS

if command -v fusermount3 >/dev/null; then fusermount=fusermount3; else fusermount=fusermount; fi

# Processes that name a path inside the lab root in their command line or environment. The
# trailing slash keeps out this script's own children, which only carry T3_LAB_ROOT itself.
lab_processes() {
  local dir
  for dir in /proc/[0-9]*; do
    if grep -qaF "${T3_LAB_ROOT}/" "$dir/cmdline" "$dir/environ" 2>/dev/null; then
      echo "${dir#/proc/}"
    fi
  done
}

lab_mounts() {
  awk -v root="${T3_LAB_ROOT}/" 'index($2, root) == 1 { print $2 }' /proc/mounts | sort -r
}

# Prints what the lab still holds. Fails if it holds anything.
report_leftovers() {
  local found=0 pid mount
  for pid in $(lab_processes); do
    echo "leftover process ${pid}: $(tr '\0\n' '  ' <"/proc/${pid}/cmdline" 2>/dev/null | cut -c1-160)" >&2
    found=1
  done
  for mount in $(lab_mounts); do
    echo "leftover mount ${mount}" >&2
    found=1
  done
  local files=
  [ -d "$T3_LAB_ROOT" ] && files="$(find "$T3_LAB_ROOT" -mindepth 1 -maxdepth 1 -printf '%f\n' | sort | tr '\n' ' ')"
  if [ -n "$files" ]; then
    echo "leftover files in ${T3_LAB_ROOT}: ${files}" >&2
    found=1
  fi
  return "$found"
}

# Unmounts, stops the lab's processes, and removes the lab root. The AppImage's mount helpers
# leave on SIGHUP once their mount is gone. It never fails: the exit handler checks what is left
# afterwards and keeps the exit code of the run.
clean_lab() {
  local pids mount
  # shellcheck disable=SC2086 # $pids is PIDs, one per word.
  for _ in 1 2 3; do
    for mount in $(lab_mounts); do "$fusermount" -uz "$mount" 2>/dev/null || true; done
    pids="$(lab_processes)"
    [ -n "$pids" ] || [ -n "$(lab_mounts)" ] || break
    [ -z "$pids" ] || kill -HUP $pids 2>/dev/null || true
    sleep 0.3
    pids="$(lab_processes)"
    [ -z "$pids" ] || kill -KILL $pids 2>/dev/null || true
    sleep 0.3
  done
  rm -rf "$T3_LAB_ROOT" || true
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
  if [ -n "$interrupted" ]; then
    echo "interrupted by SIG${interrupted}. Cleaning up the lab." >&2
    report_leftovers || true
  elif report_leftovers; then
    echo "contract run left nothing behind (${T3_LAB_ROOT})"
  else
    echo "contract run left something behind. Cleaned it up; the run fails." >&2
    [ "$code" -ne 0 ] || code=1
  fi
  clean_lab
  [ -z "${BIN:-}" ] || rm -rf "$BIN"
  if [ -e "$T3_LAB_ROOT" ] || [ -n "$(lab_processes)" ] || [ -n "$(lab_mounts)" ]; then
    echo "could not clean ${T3_LAB_ROOT}:" >&2
    report_leftovers || true
    [ "$code" -ne 0 ] || code=1
  fi
  exit "$code"
}
# Short and outside any profile: the AppImage mounts itself under the lab's TMPDIR.
BIN=
T3_LAB_ROOT="$(mktemp -d /tmp/foldbots-lab.XXXXXX)"
export T3_LAB_ROOT

trap on_exit EXIT
trap 'interrupted=INT; exit 130' INT
trap 'interrupted=TERM; exit 143' TERM

# Cargo gives each binary a second name in target/debug/deps, a hard link, and the launcher
# refuses a tool of its user's with another name: the tests run copies, one name each.
cargo build -q -p gitfilter --bin foldbots-gitfilter -p jail --bin jail-entry -p launch --bin foldbots-launch
target="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
BIN="$(mktemp -d /tmp/foldbots-lab-bin.XXXXXX)"
cp "${target}/debug/foldbots-gitfilter" "${target}/debug/jail-entry" "${target}/debug/foldbots-launch" "$BIN/"
export FOLDBOTS_GITFILTER_BIN="${BIN}/foldbots-gitfilter"
export FOLDBOTS_JAIL_ENTRY="${BIN}/jail-entry"
export FOLDBOTS_LAUNCH_BIN="${BIN}/foldbots-launch"

status=0
summary=()
IFS=',' read -r -a entries <<<"$T3_BINS"
for entry in "${entries[@]}"; do
  [ -n "$entry" ] || continue
  label="${entry%%=*}"
  echo "=== contract tests against ${label}: ${entry#*=}"
  # In the background, so `wait` returns as soon as a signal arrives and the trap runs at once.
  T3_BINS="$entry" cargo test -p t3-adapter --test contract -- --ignored --test-threads=1 "$@" &
  cargo_pid=$!
  bin_status=0
  wait "$cargo_pid" || bin_status=$?
  cargo_pid=
  if [ "$bin_status" -eq 0 ]; then summary+=("${label}: passed"); else summary+=("${label}: FAILED"); status=1; fi
done
echo "=== summary"
printf '%s\n' "${summary[@]}"
exit "$status"

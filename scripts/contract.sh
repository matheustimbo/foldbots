#!/usr/bin/env bash
# Runs the adapter's contract tests against real T3 Code servers.
# T3_BINS is a comma-separated list of label=path. By default it is the pinned stable binary from
# .cache/ alone; see scripts/contract-bins.sh.
# FOLDBOTS_CONTRACT_AT_ONCE says how many tests run at once, each with its own server: one if it is not set.
# Every lab lives under one fresh directory. When the script ends, by success, failure, Ctrl-C,
# or SIGTERM, it stops every process that names that directory, unmounts what is mounted under it,
# and removes it. A run that ended on its own and still left something fails.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# shellcheck source=scripts/leftovers.sh
source scripts/leftovers.sh
# shellcheck source=scripts/turn.sh
source scripts/turn.sh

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

T3_BINS="$(scripts/contract-bins.sh)"
export T3_BINS

# All of it takes a turn among the heavy suites of this computer. Named tests are a quick look, and take none.
[ "$#" -gt 0 ] || take_turn contract
# Short and outside any profile: the AppImage mounts itself under the lab's TMPDIR.
LAB="$(mktemp -d /tmp/foldbots-lab.XXXXXX)"
export T3_LAB_ROOT="$LAB"
guard contract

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
  T3_BINS="$entry" cargo test -p t3-adapter --test contract -- --ignored --test-threads="${FOLDBOTS_CONTRACT_AT_ONCE:-1}" "$@" &
  cargo_pid=$!
  bin_status=0
  wait "$cargo_pid" || bin_status=$?
  cargo_pid=
  if [ "$bin_status" -eq 0 ]; then summary+=("${label}: passed"); else summary+=("${label}: FAILED"); status=1; fi
done
echo "=== summary"
printf '%s\n' "${summary[@]}"
exit "$status"

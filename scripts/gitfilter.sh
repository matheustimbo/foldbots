#!/usr/bin/env bash
# Runs the .git filter's tests that mount a real FUSE filesystem and judge from the host.
# Every lab lives under one fresh directory. When the script ends, by success, failure, Ctrl-C,
# or SIGTERM, it stops every process that names that directory, unmounts what is mounted under it,
# and removes it. A run that ended on its own and still left something fails. So does a run that
# starts while an earlier one left something.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# shellcheck source=scripts/leftovers.sh
source scripts/leftovers.sh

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
for tool in git chattr pkill tail perl sha1sum cp sleep timeout; do
  command -v "$tool" >/dev/null || fail "the gitfilter tests need ${tool}. On Debian or Ubuntu: sudo apt-get install git e2fsprogs procps coreutils perl"
done
# The start tests bind-mount folders in a user namespace, and the casefold tests mount a casefold
# tmpfs there unless FOLDBOTS_GITFILTER_CASEFOLD names a casefold folder.
command -v unshare >/dev/null || fail "the gitfilter tests need unshare. On Debian or Ubuntu: sudo apt-get install util-linux"
unshare -Urm true 2>/dev/null ||
  fail "the gitfilter tests need unprivileged user namespaces. On Ubuntu: sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0"
[ -r /proc/self/mountinfo ] || fail "the gitfilter tests need /proc"

# Labs of earlier runs: their processes, and the filter's mounts wherever they are. The optional
# fields before " - " vary in number, so the type is the first field after it.
leftover="$(
  earlier "/foldbots-gitfilter."
  awk -F ' - ' '{ split($1, head, " "); split($2, tail, " ") }
    tail[1] == "fuse.foldbots-gitfilter" { print "mount " head[5] }' /proc/self/mountinfo
)"
[ -z "$leftover" ] || fail "an earlier run left this behind. Stop it first (fusermount3 -uz MOUNT, kill PID):
${leftover}"

# The suite must not pass by running nothing: a run of the whole suite runs every test the binary
# lists, and the list holds at least this many.
MIN_TESTS=79

LAB="$(mktemp -d /tmp/foldbots-gitfilter.XXXXXX)"
OUT="$(mktemp /tmp/foldbots-gitfilter-out.XXXXXX)"
export FOLDBOTS_GITFILTER_LAB="$LAB"
guard gitfilter

listed="$(cargo test -q -p gitfilter --test mount -- --ignored --list | grep -c ': test$' || true)"
[ "$listed" -ge "$MIN_TESTS" ] ||
  fail "the mount suite lists ${listed} tests, fewer than the ${MIN_TESTS} it must hold"

# In the background, so `wait` returns as soon as a signal arrives and the trap runs at once.
cargo test -p gitfilter --test mount -- --ignored "$@" >"$OUT" 2>&1 &
cargo_pid=$!
tail -n +1 -f --pid="$cargo_pid" "$OUT" &
status=0
wait "$cargo_pid" || status=$?
cargo_pid=
wait
[ "$status" -eq 0 ] || exit "$status"
ran="$(sed -n 's/^test result: ok\. \([0-9]*\) passed.*/\1/p' "$OUT" | tail -n 1)"
if [ "$#" -eq 0 ]; then
  [ "${ran:-0}" -eq "$listed" ] || fail "the mount suite ran ${ran:-0} of its ${listed} tests"
else
  [ "${ran:-0}" -ge 1 ] || fail "no mount test matched: $*"
fi

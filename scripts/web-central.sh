#!/usr/bin/env bash
# shellcheck disable=SC2329 # The cleanup function runs from the EXIT trap, which shellcheck does not follow.
# The web app and the central service together: drives the production build in
# headless Chromium against the real service (apps/web/scripts/central.mjs). The stores, the
# browser's profile and every process live under one fresh directory. When the script ends, by
# success, failure, Ctrl-C, or SIGTERM, it stops every process that names that directory and removes
# it. A run that ended on its own and still left a process fails.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

fail() {
  echo "$1" >&2
  exit 1
}

if [[ ${FOLDBOTS_WEB_DIST+x} ]]; then
  # Both check-bundle.mjs and central.mjs read apps/web/dist.
  [[ "$FOLDBOTS_WEB_DIST" -ef apps/web/dist && -f "$FOLDBOTS_WEB_DIST/index.html" ]] ||
    fail "FOLDBOTS_WEB_DIST must point to apps/web/dist containing index.html: $FOLDBOTS_WEB_DIST"
fi

# It reads /proc: on another system it would build for minutes and then fail.
[ "$(uname -s)" = Linux ] || [ -n "${FOLDBOTS_NOT_LINUX:-}" ] ||
  fail "web-central runs whole on Linux alone. Run it there or leave it to CI, or see how far it gets here: FOLDBOTS_NOT_LINUX=1 mise run web-central"

chromium="${FOLDBOTS_CHROMIUM:-/usr/bin/chromium}"
[ -x "$chromium" ] ||
  fail "this needs Chromium, and ${chromium} is not there. Install it, or name another: FOLDBOTS_CHROMIUM=/path/to/chromium mise run web-central"
for tool in node pnpm; do
  command -v "$tool" >/dev/null || fail "this needs ${tool}. Run it with: mise run web-central"
done

# A Chromium child does not always name the directory on its command line. Its environment does. One
# grep reads them all: one per process takes many seconds on a busy machine, and what was left could
# end unseen meanwhile. The name comes on stdin, or the grep would find itself.
# shellcheck disable=SC2062 # The paths are files to read, not the pattern.
lab_processes() {
  { grep -laF -f - /proc/[0-9]*/cmdline /proc/[0-9]*/environ 2>/dev/null <<<"$LAB" || true; } |
    cut -d/ -f3 | sort -un
}

driver=
interrupted=
on_exit() {
  local code=$? pids pid
  trap - EXIT INT TERM
  if [ -n "$driver" ]; then
    kill -KILL "$driver" 2>/dev/null || true
    wait "$driver" 2>/dev/null || true
  fi
  # The kernel takes a moment to end what the browser's own end stopped.
  local deadline=$((SECONDS + 5))
  while [ -z "$interrupted" ] && [ "$SECONDS" -lt "$deadline" ]; do
    pids="$(lab_processes)"
    [ -n "$pids" ] || break
    sleep 0.1
  done
  pids="$(lab_processes)"
  if [ -n "$interrupted" ]; then
    echo "interrupted by SIG${interrupted}. Cleaning up ${LAB}." >&2
  elif [ -n "$pids" ]; then
    for pid in $pids; do
      echo "leftover process ${pid}: $(tr '\0\n' '  ' <"/proc/${pid}/cmdline" 2>/dev/null | cut -c1-160)" >&2
    done
    echo "web-central run left something behind. Cleaned it up; the run fails." >&2
    [ "$code" -ne 0 ] || code=1
  fi
  for _ in 1 2 3; do
    [ -n "$pids" ] || break
    # shellcheck disable=SC2086 # $pids is PIDs, one per word.
    kill -KILL $pids 2>/dev/null || true
    sleep 0.2
    pids="$(lab_processes)"
  done
  rm -rf "$LAB" || true
  if [ -n "$pids" ] || [ -e "$LAB" ]; then
    echo "could not clean ${LAB}" >&2
    [ "$code" -ne 0 ] || code=1
  elif [ "$code" -eq 0 ]; then
    echo "web-central run left nothing behind (${LAB})"
  fi
  exit "$code"
}

cargo build -q -p central --bin foldbots-central &
service_build=$!
trap 'kill "$service_build" 2>/dev/null || true' EXIT
pnpm install --frozen-lockfile
if [[ ! ${FOLDBOTS_WEB_DIST+x} ]]; then
  # The build must name no service, whatever the caller's environment says.
  env -u VITE_FOLDBOTS_SERVICE_URL pnpm --filter @foldbots/web build
fi
node apps/web/scripts/check-bundle.mjs
wait "$service_build"
target="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"

LAB="$(mktemp -d "${TMPDIR:-/tmp}/foldbots-web-central.XXXXXX")"
trap on_exit EXIT
trap 'interrupted=INT; exit 130' INT
trap 'interrupted=TERM; exit 143' TERM

# In the background, so `wait` returns as soon as a signal arrives and the trap runs at once.
env -i PATH=/usr/bin:/bin HOME="$LAB" TMPDIR="$LAB" \
  ${FOLDBOTS_WEB_CENTRAL_CONCURRENCY+FOLDBOTS_WEB_CENTRAL_CONCURRENCY="$FOLDBOTS_WEB_CENTRAL_CONCURRENCY"} \
  "$(command -v node)" \
  apps/web/scripts/central.mjs "${target}/debug/foldbots-central" "$LAB" "$chromium" &
driver=$!
status=0
wait "$driver" || status=$?
driver=
exit "$status"

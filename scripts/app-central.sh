#!/usr/bin/env bash
# shellcheck disable=SC2329 # The cleanup function runs from the EXIT trap, which shellcheck does not follow.
# The web build of the Flutter app and the central service together: runs
# packages/foldbots_client/central/web_app_test.dart in a headless Chrome or Chromium. The stores, the
# browser's profiles and every process live under one fresh directory. When the script ends, by success,
# failure, Ctrl-C or SIGTERM, it stops every process that names that directory and removes it. A run that
# ended on its own and still left a process fails.
#
# The browser never reaches a keyring or the home of whoever runs this. apps/app/tool/chrome.dart starts it with
# HOME, every folder that XDG names and its profile under that fresh directory, with no address for the
# session's bus, with --password-store=basic (Linux: no GNOME Keyring and no KWallet) and with
# --use-mock-keychain (macOS).
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
if [[ ${FOLDBOTS_WEB_BUILD+x} ]]; then
  if [[ ! -d "$FOLDBOTS_WEB_BUILD" || ! -f "$FOLDBOTS_WEB_BUILD/index.html" ]]; then
    echo "FOLDBOTS_WEB_BUILD must name a directory containing index.html: $FOLDBOTS_WEB_BUILD" >&2
    exit 1
  fi
  command -v dart >/dev/null || {
    echo "FOLDBOTS_WEB_BUILD requires dart on PATH. Run: mise exec dart@3.14.0 -- scripts/app-central.sh" >&2
    exit 1
  }
  web_build="$(cd "$FOLDBOTS_WEB_BUILD" && pwd -P)"
  cd "$root"
else
  cd "$root"
  command -v node >/dev/null || {
    echo "this needs node. Run it with: mise run app-central" >&2
    exit 1
  }
  apps/app/tool/web.sh
  cd apps/app
  # shellcheck source=apps/app/tool/flutter.sh
  source tool/flutter.sh
  cd "$root"
  web_build="${root}/apps/app/build/web"
fi

cargo build -q -p central --bin foldbots-central
target="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
# A short name: the path of the service's socket has to fit in about 100 bytes. And the real path: the
# service refuses one with a link in it, as macOS has in /var.
LAB="$(mktemp -d "${TMPDIR:-/tmp}/fb-app.XXXXXX")"
LAB="$(cd "$LAB" && pwd -P)"

tests=
on_exit() {
  local code=$? pids
  trap - EXIT INT TERM
  if [ -n "$tests" ]; then
    kill -TERM "$tests" 2>/dev/null || true
    wait "$tests" 2>/dev/null || true
  fi
  pids="$(pgrep -f -- "$LAB" || true)"
  if [ -n "$pids" ]; then
    # shellcheck disable=SC2086 # $pids is PIDs, one per word.
    kill -KILL $pids 2>/dev/null || true
    echo "app-central left processes behind: ${pids//$'\n'/ }. Stopped them." >&2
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
TMPDIR="$LAB" FOLDBOTS_LAB="$LAB" FOLDBOTS_CENTRAL_BIN="${target}/debug/foldbots-central" \
  FOLDBOTS_WEB_BUILD="$web_build" dart test central/web_app_test.dart "$@" &
tests=$!
status=0
wait "$tests" || status=$?
tests=
exit "$status"

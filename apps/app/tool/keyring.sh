#!/usr/bin/env bash
# Linux only: the app's safe place against a real keyring, open and then locked, and against none.
#
#   tool/keyring.sh                      the store's contract
#   tool/keyring.sh <command> [args]     that command in the lab with the open keyring, such as
#                                        tool/keyring.sh xvfb-run tool/pair_loop.sh <program>
#
# The keyring is GNOME's, made for the run and removed with it. The one of whoever runs this cannot be reached. A program
# finds a keyring by the address of the session bus, by the folder of the running session, by the home and by the display
# that a question for a password opens on, and in the lab each of them is another one or is missing:
#
# - The environment is made anew (`env -i`), so nothing of the session is inherited: no address of its bus, no
#   GNOME_KEYRING_CONTROL, no DISPLAY and no WAYLAND_DISPLAY.
# - HOME and every XDG folder are in a new temporary folder, with its own `keyrings`, so a daemon that is started has no
#   other file to open, the old `~/.gnome2/keyrings` included.
# - The bus is a private one that starts no service by itself. The only keyring on it is the one started here, and nothing
#   on it can show a question. The bus of the system is named as one that is not there.
# - Before anything runs in it, the lab is checked from the inside, and the test refuses to run outside of it.
set -euo pipefail
[ "$(uname)" = Linux ] || { echo "FAIL tool/keyring.sh is for Linux: other systems have test/demo/safe_check.dart." >&2; exit 1; }
start="$PWD"
cd "$(dirname "$0")/.."
# shellcheck source=tool/flutter.sh
source tool/flutter.sh

for program in dbus-run-session gnome-keyring-daemon; do
  command -v "$program" >/dev/null || {
    echo "FAIL $program is needed: install dbus and gnome-keyring, and libsecret (libsecret-1.so.0)." >&2
    exit 1
  }
done
flutter pub get
packages="${PUB_CACHE:-$HOME/.pub-cache}"
lab="$(mktemp -d)"
trap 'rm -rf "$lab"' EXIT
mkdir -m 700 "$lab/home" "$lab/run" "$lab/data" "$lab/data/keyrings" "$lab/config" "$lab/cache" "$lab/tmp"
cat >"$lab/bus.conf" <<BUS
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:path=$lab/run/bus</listen>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
BUS
cat >"$lab/inside.sh" <<'INSIDE'
# inside.sh <open|locked|none> <command> [args]: on the private bus, with that keyring.
set -euo pipefail
lab="$FOLDBOTS_KEYRING_LAB_ROOT"
[ "$HOME" = "$lab/home" ] && [ "$XDG_RUNTIME_DIR" = "$lab/run" ] && [ "$XDG_DATA_HOME" = "$lab/data" ] &&
  [[ "$DBUS_SESSION_BUS_ADDRESS" == unix:path="$lab"/run/bus* ]] &&
  [ -z "${DISPLAY:-}${WAYLAND_DISPLAY:-}${GNOME_KEYRING_CONTROL:-}" ] ||
  { echo "FAIL this is not the lab: nothing was started" >&2; exit 1; }
keyring="$1"
shift
daemon=
trap '[ -z "$daemon" ] || kill "$daemon" 2>/dev/null || true' EXIT
case "$keyring" in
  open) printf lab | gnome-keyring-daemon --foreground --unlock --components=secrets >/dev/null 2>&1 & daemon=$! ;;
  locked) gnome-keyring-daemon --foreground --components=secrets >/dev/null 2>&1 & daemon=$! ;;
esac
if [ -n "$daemon" ]; then
  owned() {
    dbus-send --session --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus \
      org.freedesktop.DBus.NameHasOwner string:org.freedesktop.secrets 2>/dev/null | grep -q 'boolean true'
  }
  for _ in $(seq 50); do owned && break; sleep 0.1; done
  owned || { echo "FAIL the keyring of the lab did not start" >&2; exit 1; }
fi
"$@"
INSIDE

in_lab() {
  rm -f "$lab/run/bus"
  env -i PATH="$PATH" LANG=C.UTF-8 TERM="${TERM:-dumb}" HOME="$lab/home" TMPDIR="$lab/tmp" \
    XDG_RUNTIME_DIR="$lab/run" XDG_DATA_HOME="$lab/data" XDG_CONFIG_HOME="$lab/config" XDG_CACHE_HOME="$lab/cache" \
    DBUS_SYSTEM_BUS_ADDRESS="unix:path=$lab/run/no-system-bus" \
    PUB_CACHE="$packages" FOLDBOTS_FLUTTER="$flutter_sdk" FLUTTER_SUPPRESS_ANALYTICS=true \
    FOLDBOTS_KEYRING_LAB="$lab/home" FOLDBOTS_KEYRING_LAB_ROOT="$lab" \
    dbus-run-session --config-file="$lab/bus.conf" -- bash "$lab/inside.sh" "$@"
}

if [ $# -gt 0 ]; then
  cd "$start"
  in_lab open "$@"
  exit
fi
for keyring in open locked none; do
  echo "== keyring: $keyring"
  in_lab "$keyring" flutter test --no-pub --dart-define=keyring="$keyring" test/platform/keyring_lab.dart
done

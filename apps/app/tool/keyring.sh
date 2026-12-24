#!/usr/bin/env bash
# Linux only: the app's safe place against a real keyring, and against none. The keyring is GNOME's, on a session bus of
# its own and with a home of its own: the one of whoever runs this is neither read nor written. It ends with the run.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/flutter.sh

for program in dbus-run-session gnome-keyring-daemon; do
  command -v "$program" >/dev/null || {
    echo "FAIL $program is needed: install dbus and gnome-keyring, and libsecret (libsecret-1.so.0)." >&2
    exit 1
  }
done
flutter pub get
lab="$(mktemp -d)"
trap 'rm -rf "$lab"' EXIT
mkdir -m 700 "$lab/run" "$lab/data" "$lab/none"
in_lab() { env XDG_RUNTIME_DIR="$lab/run" XDG_DATA_HOME="$lab/data" "$@"; }

echo "== with a keyring"
in_lab dbus-run-session -- bash -c '
  echo -n lab | gnome-keyring-daemon --unlock --components=secrets >/dev/null
  flutter test --no-pub test/platform/keyring_lab.dart'
echo "== with none"
# A bus that starts no service by itself.
cat >"$lab/bus.conf" <<BUS
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig><type>session</type><listen>unix:tmpdir=$lab/run</listen>
<policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy></busconfig>
BUS
in_lab dbus-run-session --config-file="$lab/bus.conf" -- \
  flutter test --no-pub --dart-define=bare=true test/platform/keyring_lab.dart

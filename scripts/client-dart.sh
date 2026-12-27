#!/usr/bin/env bash
# The checks of packages/foldbots_client: format, analyzer, tests, what it does in a browser (in
# headless Chromium, built to JavaScript and to WebAssembly), and that it builds for one. Pure Dart,
# with no service. Everything the browser writes is under one fresh directory, removed at the end.
set -euo pipefail
cd "$(dirname "$0")/../packages/foldbots_client"

chromium="${FOLDBOTS_CHROMIUM:-/usr/bin/chromium}"
if [ ! -x "$chromium" ]; then
  echo "client-dart: this needs Chromium, and ${chromium} is not there. Install it, or name another: FOLDBOTS_CHROMIUM=/path/to/chromium mise run client-dart" >&2
  exit 1
fi

built="$(mktemp -d)"
trap 'rm -rf "$built"' EXIT
# Chromium writes in its HOME and in the folders that XDG names, beside its profile. Dart needs the
# real ones for its packages.
printf '#!/bin/sh\nHOME=%q XDG_CONFIG_HOME=%q XDG_CACHE_HOME=%q XDG_DATA_HOME=%q exec %q "$@"\n' \
  "$built" "$built/config" "$built/cache" "$built/data" "$chromium" >"$built/chromium"
chmod +x "$built/chromium"

dart pub get
dart format --output=none --set-exit-if-changed browser central lib test tool
dart analyze --fatal-infos
../../scripts/dart-test.sh dart
CHROME_EXECUTABLE="$built/chromium" TMPDIR="$built" ../../scripts/dart-test.sh dart -p chrome -c dart2js,dart2wasm browser
dart compile js -O1 -o "$built/web.js" tool/web_build.dart

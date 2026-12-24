#!/usr/bin/env bash
# The checks of packages/foldbots_client: format, analyzer, tests, and that it builds for a browser.
# Pure Dart, with no service.
set -euo pipefail
cd "$(dirname "$0")/../packages/foldbots_client"
built="$(mktemp -d)"
trap 'rm -rf "$built"' EXIT
dart pub get
dart format --output=none --set-exit-if-changed central lib test tool
dart analyze --fatal-infos
dart test
dart compile js -O1 -o "$built/web.js" tool/web_build.dart

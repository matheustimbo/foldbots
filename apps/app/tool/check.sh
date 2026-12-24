#!/usr/bin/env bash
# The Flutter app's checks: format, lints with no warning, the generated tokens, and every test.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/flutter.sh

flutter pub get
echo "== format"
dart format --output none --set-exit-if-changed lib test tool
echo "== analyze"
flutter analyze --no-pub
echo "== the theme's tokens are what design/ says"
dart run tool/tokens.dart --check
echo "== tests"
flutter test --no-pub --reporter failures-only "$@"

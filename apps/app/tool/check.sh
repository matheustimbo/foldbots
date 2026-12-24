#!/usr/bin/env bash
# The Flutter app's checks: format, lints with no warning, the generated tokens, and every test. What only a
# browser can say is tested in Chrome: the one that FOLDBOTS_CHROMIUM names, /usr/bin/chromium, or the one Flutter finds.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/flutter.sh

flutter pub get
echo "== no Apple team in the projects"
# Xcode and Flutter write the team of whoever builds into the project.
if grep -rnE 'DEVELOPMENT_TEAM|PROVISIONING_PROFILE' ios macos --include='*.pbxproj' --include='*.xcconfig'; then
  echo "Take the lines above out: a team is of the computer that builds, and not of this project." >&2
  exit 1
fi
echo "== format"
dart format --output none --set-exit-if-changed lib test tool
echo "== analyze"
flutter analyze --no-pub
echo "== the theme's tokens are what design/ says"
dart run tool/tokens.dart --check
echo "== tests"
flutter test --no-pub --reporter failures-only "$@"
echo "== tests in Chrome"
chromium="${FOLDBOTS_CHROMIUM:-/usr/bin/chromium}"
if [ -n "${FOLDBOTS_CHROMIUM:-}" ] || [ -x "$chromium" ]; then export CHROME_EXECUTABLE="$chromium"; fi
flutter test --no-pub --platform chrome test/platform/device_web_test.dart

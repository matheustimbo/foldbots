#!/usr/bin/env bash
# The Flutter app's checks: format, lints with no warning, the generated tokens, and every test. What only a
# browser can say is tested in Chrome: the one that FOLDBOTS_CHROMIUM names, /usr/bin/chromium, or the one Flutter finds.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/flutter.sh
# shellcheck source=scripts/at-once.sh
source ../../scripts/at-once.sh

flutter pub get
echo "== no machine's signing is in the projects"
# Xcode and Flutter write the Apple team of whoever builds into the project. This repository is public, and
# the team is each builder's own: it is set on the machine that signs, never here.
teams="$(grep -rnE 'DEVELOPMENT_TEAM *= *"?[A-Za-z0-9]' ios macos --include=project.pbxproj --include='*.xcconfig' | cut -d: -f1,2 || true)"
if [ -n "$teams" ]; then
  printf '%s\n' "$teams" "An Apple team is set in the lines above. Take it out before committing." >&2
  exit 1
fi
echo "== format"
dart format --output none --set-exit-if-changed lib test tool

in_chrome() {
  local chromium="${FOLDBOTS_CHROMIUM:-/usr/bin/chromium}"
  if [ -n "${FOLDBOTS_CHROMIUM:-}" ] || [ -x "$chromium" ]; then export CHROME_EXECUTABLE="$chromium"; fi
  flutter test --no-pub --platform chrome test/platform/device_web_test.dart
}
# In a CI run every file has an isolate of its own, as `flutter test` does it, and so has a run that names files or
# options. Else they go in a few bundles, to be compiled fewer times: see tool/bundle_tests.dart.
tests() {
  if [ -n "${CI:-}" ] || [ "$#" -gt 0 ]; then
    ../../scripts/dart-test.sh flutter --no-pub --reporter failures-only "$@"
    return
  fi
  local files=() listed file
  listed="$(dart run tool/bundle_tests.dart)"
  while IFS= read -r file; do files+=("$file"); done <<<"$listed"
  ../../scripts/dart-test.sh flutter --no-pub --reporter failures-only "${files[@]}"
}
at_once "analyze" flutter analyze --no-pub
at_once "the theme's tokens are what design/ says" dart run tool/tokens.dart --check
at_once "tests" tests "$@"
at_once "tests in Chrome" in_chrome
at_once "the Mac app that updates itself" tool/mac_follow_check.sh
all_ended

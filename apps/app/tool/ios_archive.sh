#!/usr/bin/env bash
# On a Mac: the release archive of the iOS app, signed by nobody, at build/ios/archive/Runner.xcarchive. It needs no Apple
# account. .github/workflows/ios-build.yml runs it for a pull request and for TestFlight alike.
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname)" = Darwin ] || { echo "FAIL this builds the iOS app, and needs a Mac with Xcode" >&2; exit 1; }
source tool/flutter.sh
unset "${!FLUTTER_XCODE_@}" XCODE_XCCONFIG_FILE
xcodebuild -version
flutter pub get --enforce-lockfile
flutter build ipa --release --no-pub --no-codesign
version="$(sed -n 's/^version: *\([0-9.]*\).*/\1/p' pubspec.yaml)"
python3 -I ../../scripts/testflight-app.py build/ios/archive/Runner.xcarchive/Products/Applications/Runner.app "$version"

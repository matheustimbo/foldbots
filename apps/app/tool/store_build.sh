#!/usr/bin/env bash
# On a Mac: the release that goes to TestFlight, signed by nobody that Apple knows, packed as a tar. It needs no Apple
# account. .github/workflows/apple-build.yml runs it for a pull request and for TestFlight alike.
# Usage: tool/store_build.sh ios|mac <file.tar.gz>      The tar has Runner.xcarchive, or FoldBots.app.
set -euo pipefail
[ "$#" = 2 ] || { echo "FAIL usage: tool/store_build.sh ios|mac <file.tar.gz>" >&2; exit 1; }
tar="$(cd "$(dirname "$2")" && pwd)/$(basename "$2")"
cd "$(dirname "$0")/.."
[ "$(uname)" = Darwin ] || { echo "FAIL this builds an app of Apple's systems, and needs a Mac with Xcode" >&2; exit 1; }
source tool/flutter.sh
unset "${!FLUTTER_XCODE_@}" XCODE_XCCONFIG_FILE
xcodebuild -version
flutter pub get --enforce-lockfile
case "$1" in
  ios)
    flutter build ipa --release --no-pub --no-codesign
    built=build/ios/archive/Runner.xcarchive
    ;;
  mac)
    # Signed for this machine alone, and perhaps without the sandbox: Flutter leaves it out where it sees a CI. Both are
    # replaced when the app is signed.
    flutter build macos --release --no-pub
    built=build/macos/Build/Products/Release/FoldBots.app
    # Apple refuses a Mac app without the largest picture of its icon, and looks for it in here.
    xcrun assetutil --info "$built/Contents/Resources/Assets.car" >build/icon.json
    python3 -I -c 'import json, sys; sys.exit(not any(one.get("Name") == "AppIcon" and one.get("PixelWidth") == 1024 for one in json.load(open(sys.argv[1]))))' build/icon.json ||
      { echo "FAIL the icon has no picture of 1024 pixels" >&2; exit 1; }
    ;;
  *) echo "FAIL it builds ios or mac" >&2; exit 1 ;;
esac
version="$(sed -n 's/^version: *\([0-9.]*\).*/\1/p' pubspec.yaml)"
python3 -I ../../scripts/testflight-app.py "$1" "$built" "$version"
# In a tar, for an artifact of GitHub keeps no mode and no link. Without the attributes that this Mac gave the files.
COPYFILE_DISABLE=1 tar -czf "$tar" -C "$(dirname "$built")" "$(basename "$built")"

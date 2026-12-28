#!/usr/bin/env bash
# The cases of scripts/ci-areas.sh.
set -euo pipefail
cd "$(dirname "$0")"

failed=0
# $1: the areas that are to run. The rest: the changed paths.
expect() {
  local want="$1" got
  shift
  got="$(printf '%s\n' "$@" | ./ci-areas.sh | sed -n 's/=true$//p' | tr '\n' ' ')"
  [ "${got% }" = "$want" ] || { echo "FAIL $*: ran '${got% }', not '${want}'" >&2; failed=1; }
}

expect "rust web client app" crates/central/src/lib.rs
expect "web app" apps/web/src/i18n/pt.json
expect "web app" design/tokens.json
expect "web app" packages/foldies/data/geometry.json
expect "client app ios" packages/foldbots_client/lib/foldbots_client.dart
expect "client app" packages/foldbots_client/test/client_test.dart
expect "client app" apps/app/tool/chrome.dart
expect "app ios" packages/foldies_flutter/lib/foldies_flutter.dart
expect "app" packages/foldies_flutter/tool/drawing.mjs
expect "app ios" apps/app/lib/main.dart docs/flutter-app.md
expect "app ios" apps/app/pubspec.lock
expect "app ios" apps/app/ios/Runner/Info.plist
expect "app ios" apps/app/tool/ios_archive.sh
expect "app" apps/app/test/kit.dart apps/app/android/build.gradle.kts apps/app/web/index.html apps/app/tool/web.sh
# The icons are drawn by packages/foldies, whose check reads them.
expect "web app ios" apps/app/ios/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json
expect "web app" apps/app/macos/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json
expect "ios" .github/workflows/ios-build.yml scripts/testflight-app.py
# Their cases run in every pull request (.github/workflows/ios.yml).
expect "" .github/workflows/testflight.yml .github/workflows/ios.yml scripts/testflight-send.sh docs/testflight.md
expect "" README.md AGENTS.md
expect "rust web client app ios" apps/app/lib/main.dart crates/jail/src/lib.rs
# What reaches everything: what builds and runs the rest, what tests read, and what nobody named.
for path in Cargo.lock mise.toml pnpm-lock.yaml .github/workflows/ci.yml scripts/node.sh docs/install.md \
  packages/foldies-new/a.ts apps/new/a a; do
  expect "rust web client app" "$path"
done
expect "rust web client app ios" packages/client-contract-dart/lib/a.dart
expect "rust web client app ios" .fvmrc
expect "rust web client app ios" ""
# A path that nobody named does not reach `ios`, so every package of this repository that the app takes has to be named.
taken="$(sed -n 's|^ *path: "\.\./\.\./\(.*\)"$|\1|p' ../apps/app/pubspec.lock)"
[ -n "$taken" ] || { echo "FAIL apps/app/pubspec.lock names no package of this repository" >&2; failed=1; }
for package in $taken; do
  printf '%s\n' "$package/lib/a.dart" | ./ci-areas.sh | grep -qx ios=true ||
    { echo "FAIL the iOS app is built from $package, and a change there does not reach ios" >&2; failed=1; }
done
[ "$failed" = 0 ] && echo "ci-areas: every case holds"
exit "$failed"

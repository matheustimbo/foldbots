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
expect "client app ios mac" packages/foldbots_client/lib/foldbots_client.dart
expect "client app" packages/foldbots_client/test/client_test.dart
expect "client app" apps/app/tool/chrome.dart
expect "app ios mac" packages/foldies_flutter/lib/foldies_flutter.dart
expect "app" packages/foldies_flutter/tool/drawing.mjs
expect "app ios mac" apps/app/lib/main.dart docs/flutter-app.md
expect "app ios mac" apps/app/pubspec.lock
expect "app ios" apps/app/ios/Runner/Info.plist
expect "app mac" apps/app/macos/Runner/Info.plist apps/app/macos/Runner/Release.entitlements
expect "app trial" apps/app/tool/mac_trial.sh
for path in mac_follow.sh mac_follow_check.sh mac_trial_check.sh iphone_trial.sh apple.sh; do expect "app trial" "apps/app/tool/$path"; done
expect "app ios mac swift" apps/app/Pictures.swift
expect "app swift" apps/app/tool/pictures_check.sh apps/app/tool/pictures_check.swift apps/app/tool/pictures_flutter.swift
expect "app swift" apps/app/test/platform/photos/marked.heic
expect "app ios mac trial" apps/app/tool/flutter.sh
expect "app ios mac" apps/app/tool/store_build.sh
expect "app" apps/app/test/kit.dart apps/app/android/build.gradle.kts apps/app/web/index.html apps/app/tool/web.sh
# The icons are drawn by packages/foldies, whose check reads them.
expect "web app ios" apps/app/ios/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json
expect "web app mac" apps/app/macos/Runner/Assets.xcassets/AppIcon.appiconset/Contents.json
expect "ios mac" .github/workflows/apple-build.yml scripts/testflight-app.py
# Their cases run in every pull request (.github/workflows/apple.yml).
expect "" .github/workflows/testflight.yml scripts/testflight-send.sh docs/testflight.md
expect "trial swift" .github/workflows/apple.yml
expect "" README.md AGENTS.md
expect "rust web client app ios mac" apps/app/lib/main.dart crates/jail/src/lib.rs
# What reaches everything: what builds and runs the rest, what tests read, and what nobody named.
for path in Cargo.lock mise.toml pnpm-lock.yaml .github/workflows/ci.yml scripts/node.sh docs/install.md \
  packages/foldies-new/a.ts apps/new/a a; do
  expect "rust web client app" "$path"
done
expect "rust web client app ios mac" packages/client-contract-dart/lib/a.dart
expect "rust web client app ios mac" .fvmrc
expect "rust web client app ios mac trial swift" ""
# A path that nobody named reaches neither app, so every package of this repository that the app takes has to be named.
taken="$(sed -n 's|^ *path: "\.\./\.\./\(.*\)"$|\1|p' ../apps/app/pubspec.lock)"
[ -n "$taken" ] || { echo "FAIL apps/app/pubspec.lock names no package of this repository" >&2; failed=1; }
for package in $taken; do
  for area in ios mac; do
    grep -qx "$area=true" <<<"$(./ci-areas.sh <<<"$package/lib/a.dart")" ||
      { echo "FAIL the app is built from $package, and a change there does not reach $area" >&2; failed=1; }
  done
done
[ "$failed" = 0 ] && echo "ci-areas: every case holds"
exit "$failed"

#!/usr/bin/env bash
# Says which jobs of CI a pull request's changes can reach. The changed paths come on standard input, one to
# a line. Prints `rust=`, `web=`, `client=`, `app=`, `ios=`, `mac=`, `trial=` and `swift=`, each true or false, for
# $GITHUB_OUTPUT.
#
# A path that is not named here reaches every job, so a new folder is tested whole until someone says
# otherwise. A run on main always runs every job: scripts/ci-tested.sh takes no run that left one out.
#
# - rust: the crates, and every suite that runs them
# - web: apps/web and packages/foldies
# - client: packages/foldbots_client and the client contract's packages
# - app: apps/app and packages/foldies_flutter
# - ios, mac: what the iOS app and the Mac app are built from. They say which pull requests build each
#   (.github/workflows/apple.yml) and which merges go to TestFlight (scripts/testflight-due.sh). A path that is not named
#   here reaches neither: a build for each change of the service would say nothing. scripts/ci-areas-check.sh holds that
#   no package of the app is missing.
# - trial: the scripts that build and update the app on the owner's own Mac, whose cases run on one (apple.yml)
# - swift: what the app does in Swift of its own, whose cases run on a Mac (apple.yml)
set -euo pipefail

rust=false web=false client=false app=false ios=false mac=false trial=false swift=false any=false
while IFS= read -r path; do
  [ -n "$path" ] || continue
  any=true
  case "$path" in
    # The web app's build reads a Rust table, and both clients are tested against the service.
    # The integration jobs consume the web and Flutter builds.
    crates/*) rust=true web=true client=true app=true ;;
    # Drawn by packages/foldies/tools/icon.mjs, whose check reads them.
    apps/app/ios/Runner/Assets.xcassets/*) web=true app=true ios=true ;;
    apps/app/macos/Runner/Assets.xcassets/*) web=true app=true mac=true ;;
    # The client's own test of the web build drives the browser with it.
    apps/app/tool/chrome.dart) client=true app=true ;;
    # The Flutter app takes its texts from apps/web/src/i18n, its colours from design/ and
    # packages/foldies, and its avatars are held to those of packages/foldies.
    apps/web/* | design/* | packages/foldies/*) web=true app=true ;;
    packages/foldbots_client/test/*) client=true app=true ;;
    packages/foldbots_client/*) client=true app=true ios=true mac=true ;;
    packages/foldies_flutter/lib/* | packages/foldies_flutter/pubspec.yaml) app=true ios=true mac=true ;;
    apps/app/tool/store_build.sh) app=true ios=true mac=true ;;
    apps/app/tool/flutter.sh) app=true ios=true mac=true trial=true ;;
    apps/app/tool/mac_follow* | apps/app/tool/mac_trial* | apps/app/tool/iphone_trial.sh | apps/app/tool/apple.sh) app=true trial=true ;;
    apps/app/ios/*) app=true ios=true ;;
    apps/app/macos/*) app=true mac=true ;;
    apps/app/Pictures.swift) app=true ios=true mac=true swift=true ;;
    apps/app/tool/pictures_* | apps/app/test/platform/photos/*) app=true swift=true ;;
    apps/app/test/* | apps/app/tool/* | apps/app/perf/* | apps/app/android/* | apps/app/linux/* | \
      apps/app/web/* | apps/app/windows/*) app=true ;;
    apps/app/*) app=true ios=true mac=true ;;
    packages/foldies_flutter/* | docs/flutter-app.md) app=true ;;
    packages/client-contract-dart/* | .fvmrc) rust=true web=true client=true app=true ios=true mac=true ;;
    .github/workflows/apple-build.yml | scripts/testflight-app.py) ios=true mac=true ;;
    .github/workflows/apple.yml) trial=true swift=true ;; # It has those jobs.
    # Their cases (scripts/testflight-check.sh) run in every pull request.
    .github/workflows/testflight.yml | scripts/testflight-* | docs/testflight.md) ;;
    README.md | AGENTS.md | LICENSE) ;;
    *) rust=true web=true client=true app=true ;;
  esac
done
# No path at all is a question that went wrong, not a change of nothing.
[ "$any" = true ] || rust=true web=true client=true app=true ios=true mac=true trial=true swift=true
printf '%s\n' "rust=$rust" "web=$web" "client=$client" "app=$app" "ios=$ios" "mac=$mac" "trial=$trial" "swift=$swift"

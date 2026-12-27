#!/usr/bin/env bash
# Says which jobs of CI a pull request's changes can reach. The changed paths come on standard input, one to
# a line. Prints `rust=`, `web=`, `client=` and `app=`, each true or false, for $GITHUB_OUTPUT.
#
# A path that is not named here reaches every job, so a new folder is tested whole until someone says
# otherwise. A run on main always runs every job: scripts/ci-tested.sh takes no run that left one out.
#
# - rust: the crates, and every suite that runs them
# - web: apps/web and packages/foldies
# - client: packages/foldbots_client and the client contract's packages
# - app: apps/app and packages/foldies_flutter
set -euo pipefail

rust=false web=false client=false app=false any=false
while IFS= read -r path; do
  [ -n "$path" ] || continue
  any=true
  case "$path" in
    # The web app's build reads a Rust table, and both clients are tested against the service.
    # The integration jobs consume the web and Flutter builds.
    crates/*) rust=true web=true client=true app=true ;;
    # The client's own test of the web build drives the browser with it.
    apps/app/tool/chrome.dart) client=true app=true ;;
    # The Flutter app takes its texts from apps/web/src/i18n, its colours from design/ and
    # packages/foldies, and its avatars are held to those of packages/foldies.
    apps/web/* | design/* | packages/foldies/*) web=true app=true ;;
    packages/foldbots_client/*) client=true app=true ;;
    packages/foldies_flutter/* | apps/app/* | docs/flutter-app.md) app=true ;;
    README.md | AGENTS.md | LICENSE) ;;
    *) rust=true web=true client=true app=true ;;
  esac
done
# No path at all is a question that went wrong, not a change of nothing.
[ "$any" = true ] || rust=true web=true client=true app=true
printf '%s\n' "rust=$rust" "web=$web" "client=$client" "app=$app"

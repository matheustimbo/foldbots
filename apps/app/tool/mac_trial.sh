#!/usr/bin/env bash
# The Mac app to try, built from this checkout and put at ~/Applications/FoldBots.app.
#
#   git pull && apps/app/tool/mac_trial.sh
#
# It is a profile build with no team, signed for this computer alone ("Sign to Run Locally"): a trial, which keeps its login
# apart from the one of a release (docs/flutter-app.md). The app that is there stays until the new one is built and checked.
# One that is running is never replaced nor ended, and the keychain is never touched.
set -euo pipefail
cd "$(dirname "$0")/.."
stop() { printf 'FAIL %s\n' "$@" >&2; exit 1; }
[ "$(uname)" = Darwin ] || stop "this builds the Mac app, and needs a Mac"

folder="$HOME/Applications"
app="$folder/FoldBots.app"
products="$PWD/build/macos/Build/Products/Profile"
built="$products/FoldBots.app"

# Whether a bundle and each framework in it are signed ad hoc, by no team and with no provisioning profile.
has_no_team() {
  local part signed
  [ -z "$(find "$1" -name '*.provisionprofile' -print -quit)" ] || return 1
  for part in "$1" "$1"/Contents/Frameworks/*; do
    [ -e "$part" ] || continue
    signed="$(codesign -dv "$part" 2>&1)" || return 1
    grep -qx 'Signature=adhoc' <<<"$signed" && grep -qx 'TeamIdentifier=not set' <<<"$signed" || return 1
  done
}
hash_of() { codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p'; }
refuse_running() {
  local program="$app/Contents/MacOS/FoldBots"
  [ -e "$program" ] || return 0
  # lsof says who has the program open, by its file and not by a name.
  [ -z "$(lsof -t -- "$program" 2>/dev/null || true)" ] ||
    stop "FoldBots is running. Quit it (Command-Q) and run this again. The app that is there was not changed."
}

if [ -e "$app" ] || [ -L "$app" ]; then
  id="$(plutil -extract CFBundleIdentifier raw -o - "$app/Contents/Info.plist" 2>/dev/null || true)"
  if [ -L "$app" ] || [ "$id" != dev.foldbots.app ] || ! has_no_team "$app"; then
    stop "$app is not a trial of FoldBots. Move it away and run this again."
  fi
fi
refuse_running
if grep -rqE 'CODE_SIGN_IDENTITY[^=]*= *"?[^"[:space:]-]' macos --include=project.pbxproj --include='*.xcconfig'; then
  stop "the project in macos/ names a certificate to sign with (CODE_SIGN_IDENTITY). Take it out and run this again."
fi

source tool/flutter.sh
# Flutter hands these to Xcode as settings. None of the environment gets there, and the team is none whatever the project
# says. The identity is left to the project, where it is "-": as a setting for all it signs parts that Xcode leaves alone.
unset "${!FLUTTER_XCODE_@}"
# Xcode does not always seal the app again when only a part inside it changed, so nothing of an earlier build stays.
rm -rf "$products"
FLUTTER_XCODE_DEVELOPMENT_TEAM='' nice -n 10 flutter build macos --profile

has_no_team "$built" || stop "the build carries a team or a provisioning profile, and was not installed: $built"
codesign --verify --deep --strict "$built" || stop "the signature of the build is not whole: $built"

mkdir -p "$folder"
# In the same folder, so that each move is a rename. Whatever stops this in the middle puts the old app back.
aside="$(mktemp -d "$folder/.foldbots-trial.XXXXXX")"
put_back() {
  [ -e "$app" ] || [ ! -e "$aside/old.app" ] || mv "$aside/old.app" "$app"
  rm -rf "$aside"
}
trap put_back EXIT
trap 'exit 1' INT TERM HUP
ditto "$built" "$aside/new.app"
refuse_running
before=
if [ -e "$app" ]; then
  before="$(hash_of "$app")"
  mv "$app" "$aside/old.app"
fi
mv "$aside/new.app" "$app"

changes=
[ -z "$(git status --porcelain 2>/dev/null)" ] || changes=", with changes that are not committed"
echo "ok $app is $(git log -1 --format='%h %s')$changes"
if [ -n "$before" ] && [ "$before" != "$(hash_of "$app")" ]; then
  cat <<'SAID'
   This is another program to the login keychain, which may not give it the login that the last one kept. If the app says
   "Não deu para abrir" and trying again does not help: quit it, delete the item dev.foldbots.app.trial in Keychain Access,
   open the app again and use a new link.
SAID
fi

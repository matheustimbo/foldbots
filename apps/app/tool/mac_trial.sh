#!/usr/bin/env bash
# The Mac app to try, built from this checkout and put at ~/Applications/FoldBots.app.
#
#   git pull && apps/app/tool/mac_trial.sh
#   apps/app/tool/mac_trial.sh --beside     leaves the app there alone, and puts this one at "FoldBots new.app" beside it
#
# It is a profile build: a trial, which keeps its login apart from the one of a release (docs/flutter-app.md). The owner's
# own team signs it when this Mac names one (tool/apple.sh), and then the next version is the same program to the login
# keychain. With none it is signed for this computer alone ("Sign to Run Locally").
#
# The app that is there stays until the new one is built and checked. One that is running is never replaced nor ended, and
# this never reads or changes what the keychain keeps for the app.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/apple.sh
[ "$(uname)" = Darwin ] || stop "this builds the Mac app, and needs a Mac"

folder="$HOME/Applications"
app="$folder/FoldBots.app"
beside="$folder/FoldBots new.app"
products="$PWD/build/macos/Build/Products/Profile"
built="$products/FoldBots.app"
case "$#:${1-}" in
  0:) to="$app" ;;
  1:--beside) to="$beside" ;;
  *) stop "it takes nothing, or --beside" ;;
esac
read_apple_team

hash_of() { codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p'; }
# lsof says who has the program open, by its file and not by a name.
runs() { [ -e "$1" ] && [ -n "$(lsof -t -- "$1/Contents/MacOS/FoldBots" 2>/dev/null || true)" ]; }
refuse_running() {
  ! runs "$to" || stop "FoldBots is running. Quit it (Command-Q) and run this again. The app that is there was not changed."
}
is_trial() {
  [ ! -L "$1" ] && [ "$(plutil -extract CFBundleIdentifier raw -o - "$1/Contents/Info.plist" 2>/dev/null || true)" = dev.foldbots.app ] &&
    { signed_by "" "$1" || { [ -n "$apple_team" ] && signed_by "$apple_team" "$1"; }; }
}

if [ -e "$to" ] || [ -L "$to" ]; then
  is_trial "$to" || stop "$to is not a trial of FoldBots that this Mac's settings made. Move it away and run this again."
fi
refuse_running
if grep -rqE 'CODE_SIGN_IDENTITY[^=]*= *"?[^"[:space:]-]' macos --include=project.pbxproj --include='*.xcconfig'; then
  stop "the project in macos/ names a certificate to sign with (CODE_SIGN_IDENTITY). Take it out and run this again."
fi

source tool/flutter.sh
# Xcode does not always seal the app again when only a part inside it changed, so nothing of an earlier build stays.
rm -rf "$products"
# The team is this one or none, whatever the project says. With none the identity is left to the project, where it is "-".
export FLUTTER_XCODE_DEVELOPMENT_TEAM="$apple_team"
[ -z "$apple_team" ] || export FLUTTER_XCODE_CODE_SIGN_IDENTITY="Apple Development"
nice -n 10 flutter build macos --profile 2>&1 | without_team

[ -z "$(find "$built" -name '*.provisionprofile' -print -quit)" ] ||
  stop "the build has a provisioning profile, and was not installed: $built"
signed_by "$apple_team" "$built" ||
  stop "the build is not signed by the team that this Mac names, or by none when it names none. It was not installed: $built"
codesign --verify --deep --strict "$built" || stop "the signature of the build is not whole: $built"

mkdir -p "$folder"
# In the same folder, so that each move is a rename. Whatever stops this in the middle puts the old app back.
aside="$(mktemp -d "$folder/.foldbots-trial.XXXXXX")"
put_back() {
  [ -e "$to" ] || [ ! -e "$aside/old.app" ] || mv "$aside/old.app" "$to"
  rm -rf "$aside"
}
trap put_back EXIT
trap 'exit 1' INT TERM HUP
ditto "$built" "$aside/new.app"
refuse_running
# Whether the login that the app there kept is for this one too: the same program, or the same team.
same=yes
if [ -e "$app" ] && [ "$(hash_of "$app")" != "$(hash_of "$built")" ]; then
  [ -n "$apple_team" ] && signed_by "$apple_team" "$app" || same=
fi
[ ! -e "$to" ] || mv "$to" "$aside/old.app"
mv "$aside/new.app" "$to"

changes=
[ -z "$(git status --porcelain 2>/dev/null)" ] || changes=", with changes that are not committed"
echo "ok $to is $(git log -1 --format='%h %s')$changes"
if [ "$to" = "$app" ] && is_trial "$beside" 2>/dev/null && ! runs "$beside"; then
  rm -rf "$beside"
fi
if [ -z "$same" ]; then
  cat <<'SAID'
   This is another program to the login keychain, which may not give it the login that the last one kept. If the app says
   "Não deu para abrir" and trying again does not help: quit it, delete the item dev.foldbots.app.trial in Keychain Access,
   open the app again and use a new link.
SAID
fi

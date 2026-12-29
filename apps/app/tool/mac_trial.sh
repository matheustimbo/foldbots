#!/usr/bin/env bash
# The Mac app to try, built from this checkout and put at ~/Applications/FoldBots.app.
#
#   git pull && apps/app/tool/mac_trial.sh
#   apps/app/tool/mac_trial.sh --beside     leaves the app there alone, and puts this one at "FoldBots new.app" beside it
#   apps/app/tool/mac_trial.sh --swap       builds nothing, and puts the one beside in the place of the app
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
swap=
case "$#:${1-}" in
  0:) to="$app" ;;
  1:--beside) to="$beside" ;;
  1:--swap) to="$app" swap=yes ;;
  *) stop "it takes nothing, --beside or --swap" ;;
esac
read_apple_team

hash_of() { codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p'; }
# lsof says who has the program open, by its file and not by a name. It has to find this script first: from one that cannot
# run or see, "nobody" is no answer.
runs() {
  local lsof=/usr/sbin/lsof program="$1/Contents/MacOS/FoldBots"
  [ -e "$program" ] || return 1
  [ "$("$lsof" -t -a -p $$ -d cwd 2>/dev/null || true)" = $$ ] || stop "$lsof does not say which programs run, so nothing was replaced"
  [ -n "$("$lsof" -t -- "$program" 2>/dev/null || true)" ]
}
refuse_running() {
  if runs "$to" || { [ -n "$swap" ] && runs "$beside"; }; then
    not_now "FoldBots is running. Quit it (Command-Q) and run this again. The app that is there was not changed."
  fi
}
is_trial() {
  [ ! -L "$1" ] && [ "$(plutil -extract CFBundleIdentifier raw -o - "$1/Contents/Info.plist" 2>/dev/null || true)" = dev.foldbots.app ] &&
    { signed_by "" "$1" || { [ -n "$apple_team" ] && signed_by "$apple_team" "$1"; }; }
}

refuse_other() {
  { [ ! -e "$to" ] && [ ! -L "$to" ]; } || is_trial "$to" ||
    stop "$to is not a trial of FoldBots that this Mac's settings made. Move it away and run this again."
}

# What is moved away while an app is replaced, and which one it was. It is in the same folder, so that each move is a rename.
aside="$folder/.foldbots-trial"
clean_up() {
  local was
  if [ -e "$aside/old.app" ]; then
    was="$(cat "$aside/was")"
    [ "$was" = "$app" ] || [ "$was" = "$beside" ] || stop "$aside has an app of before, and does not say which. Look at it, and move it away"
    if [ ! -e "$was" ] && [ ! -L "$was" ]; then
      mv "$aside/old.app" "$was"
      echo "put back $was"
    fi
    rm -rf "$aside/old.app"
  fi
  rm -rf "$aside"
}
take_lock
# A run that was killed between the moves left the app there.
clean_up

refuse_other
refuse_running
mkdir "$aside"
if [ -n "$swap" ]; then
  new="$beside"
  is_trial "$new" || stop "$new is not there, or is not a trial of FoldBots that this Mac's settings made. Nothing was replaced"
else
  if grep -rqE 'CODE_SIGN_IDENTITY[^=]*= *"?[^"[:space:]-]' macos --include=project.pbxproj --include='*.xcconfig'; then
    stop "the project in macos/ names a certificate to sign with (CODE_SIGN_IDENTITY). Take it out and run this again."
  fi

  source tool/flutter.sh
  # Xcode does not always seal the app again when only a part inside it changed, so nothing of an earlier build stays.
  rm -rf "$products"
  # The team is this one or none, whatever the project says, and with none nothing of this Mac's certificates is looked for.
  export FLUTTER_XCODE_DEVELOPMENT_TEAM="$apple_team" FLUTTER_XCODE_CODE_SIGN_IDENTITY=-
  [ -z "$apple_team" ] || FLUTTER_XCODE_CODE_SIGN_IDENTITY="Apple Development"
  echo "== building, which takes a minute or more"
  quietly "the build failed, and nothing was replaced" nice -n 10 flutter build macos --profile

  # What is checked is the copy that is installed, which no other build writes to.
  new="$aside/new.app"
  quietly "the build could not be copied" ditto "$built" "$new"
fi
[ -z "$(find "$new" -name '*.provisionprofile' -print -quit)" ] || stop "the build has a provisioning profile. It was not installed"
check_signed "$apple_team" "$new"
# The build takes a minute or more, in which another app may have come there.
refuse_other
refuse_running
# Whether the login that the app there kept is for this one too: the same program, or the same team.
same=yes
if [ -e "$app" ] && [ "$(hash_of "$app")" != "$(hash_of "$new")" ]; then
  [ -n "$apple_team" ] && signed_by "$apple_team" "$app" || same=
fi
if [ -e "$to" ]; then
  printf '%s\n' "$to" >"$aside/was"
  mv "$to" "$aside/old.app"
fi
mv "$new" "$to"

changes=
[ -z "$(git status --porcelain 2>/dev/null)" ] || changes=", with changes that are not committed"
what="$(git log -1 --format='%h %s')$changes"
# Which commit the one beside was built from, this checkout does not know.
[ -z "$swap" ] || what="the one that was beside it"
echo "ok $to is $what"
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

#!/usr/bin/env bash
# The cases of tool/mac_trial.sh and tool/iphone_trial.sh, on a Mac: what they refuse, keep and replace. The Flutter is a stand-in that makes a
# small signed bundle, and the checkout and the home are temporary ones: the owner's app, login keychain and certificates
# have no part in it, nor has any device. No team can sign here: the stand-in for codesign says the one that a bundle names.
#
#   apps/app/tool/mac_trial_check.sh [part...]     all of them, at once, or those: install refuse moves swap iphone
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname)" = Darwin ] || { echo "FAIL this needs a Mac: it signs and replaces a Mac app" >&2; exit 1; }
command -v cc >/dev/null || { echo "FAIL this needs a C compiler: xcode-select --install" >&2; exit 1; }
if [ "$#" != 1 ]; then
  # shellcheck source=scripts/at-once.sh
  source ../../scripts/at-once.sh
  [ "$#" -gt 0 ] || set -- refuse moves swap install iphone
  for part in "$@"; do at_once "$part" tool/mac_trial_check.sh "$part"; done
  all_ended
  exit
fi

lab="$(cd "$(mktemp -d)" && pwd -P)"
running=
trap '[ -z "$running" ] || kill "$running" 2>/dev/null || true; rm -rf "$lab"' EXIT
pinned="$(sed -n 's/.*"flutter": *"\([^"]*\)".*/\1/p' ../../.fvmrc)"
home="$lab/home"
app="$home/Applications/FoldBots.app"
new="$home/Applications/FoldBots new.app"
made="$lab/made/FoldBots.app"
repo="$lab/repo"
products="$repo/apps/app/build/macos/Build/Products/Profile"
mkdir -p "$lab/sdk/bin/cache" "$lab/bin" "$repo/apps/app/tool" "$repo/apps/app/macos"
cp tool/mac_trial.sh tool/iphone_trial.sh tool/apple.sh tool/flutter.sh "$repo/apps/app/tool/"
cp ../../.fvmrc "$repo/"
git -C "$repo" init -q
git -C "$repo" -c user.name=lab -c user.email=lab@example.com -c commit.gpgsign=false commit -q --allow-empty -m lab
printf '{"frameworkVersion": "%s"}\n' "$pinned" >"$lab/sdk/bin/cache/flutter.version.json"
printf '#include <unistd.h>\nint main(void) { sleep(60); return 0; }\n' >"$lab/main.c"
cc -o "$lab/program" "$lab/main.c"
cat >"$lab/bin/codesign" <<'SIGN'
#!/usr/bin/env bash
bundle="${*: -1}"
for named in "$bundle/Contents/Resources/team" "$bundle/Resources/team" "$bundle/team"; do
  case "$1" in -d*) [ ! -e "$named" ] || {
    /usr/bin/codesign "$@" 2>&1 | sed -e 's/^Signature=adhoc$/Signature size=9000/' -e "s/^TeamIdentifier=.*/TeamIdentifier=$(cat "$named")/" >&2
    exit 0
  } ;; esac
done
exec /usr/bin/codesign "$@"
SIGN
cat >"$lab/bin/xcrun" <<'XCRUN'
#!/usr/bin/env bash
[ "$1 $2 $3" != "devicectl list devices" ] || { cp "$LAB/devices" "$5"; exit 0; }
[ ! -e "$LAB/phone-refuses" ] || { cat "$LAB/phone-refuses"; exit 1; }
echo "$*" >>"$LAB/installed"
XCRUN
# As the two are, but for what a case asks: a signal once the old app is moved away, or a copy that is not the build.
cat >"$lab/bin/mv" <<'MV'
#!/usr/bin/env bash
/bin/mv "$@" || exit
case "${*: -1}" in */old.app) [ ! -e "$LAB/signal" ] || kill -"$(cat "$LAB/signal")" "$PPID" ;; esac
MV
cat >"$lab/bin/ditto" <<'DITTO'
#!/usr/bin/env bash
/usr/bin/ditto "$@" || exit
case "${*: -1}" in */new.app) [ ! -e "$LAB/copy-differs" ] || touch "${*: -1}/Contents/Resources/half" ;; esac
DITTO
# Of all that runs, what is of this lab: the other parts run the same scripts at the same time.
cat >"$lab/bin/ps" <<'PS'
#!/usr/bin/env bash
case "$1" in -ax*) /bin/ps "$@" | grep -F "$LAB" ;; *) exec /bin/ps "$@" ;; esac
PS
# One that finds nothing: who asks for the first in PATH is told that no app runs.
printf '#!/bin/sh\nexit 1\n' >"$lab/bin/lsof"
chmod +x "$lab/bin/"*

# bundle <folder> <what is in it> [<identifier> [<team>]]
bundle() {
  rm -rf "$1"
  mkdir -p "$1/Contents/MacOS" "$1/Contents/Resources"
  cp "$lab/program" "$1/Contents/MacOS/FoldBots"
  printf '%s' "$2" >"$1/Contents/Resources/version"
  [ -z "${4-}" ] || printf '%s' "$4" >"$1/Contents/Resources/team"
  plutil -create xml1 "$1/Contents/Info.plist"
  plutil -insert CFBundleIdentifier -string "${3:-dev.foldbots.app}" "$1/Contents/Info.plist"
  plutil -insert CFBundleExecutable -string FoldBots "$1/Contents/Info.plist"
  plutil -insert CFBundlePackageType -string APPL "$1/Contents/Info.plist"
  codesign --force --sign - "$1" 2>/dev/null
}

# framework <Frameworks> <team or nothing>: one of a Mac, or a flat one as an iPhone has when the folder is no "Contents".
framework() {
  local at="$1/Some.framework" in="$1/Some.framework" to="$1/Some.framework"
  rm -rf "$at"
  case "$1" in */Contents/*) in="$at/Versions/A"; to="$in/Resources" ;; esac
  mkdir -p "$to"
  cp "$lab/program" "$in/Some"
  plutil -create xml1 "$to/Info.plist"
  plutil -insert CFBundleIdentifier -string com.example.some "$to/Info.plist"
  plutil -insert CFBundleExecutable -string Some "$to/Info.plist"
  plutil -insert CFBundlePackageType -string FMWK "$to/Info.plist"
  [ -z "$2" ] || printf '%s' "$2" >"$to/team"
  [ "$in" = "$at" ] || { ln -s A "$at/Versions/Current"; ln -s Versions/Current/Some "$at/Some"; ln -s Versions/Current/Resources "$at/Resources"; }
  codesign --force --sign - "$at" 2>/dev/null
}

# It gives the bundle of the case, and keeps what it was asked and the signing that it was given.
cat >"$lab/sdk/bin/flutter" <<'SDK'
#!/usr/bin/env bash
set -eu
echo "$*|${FLUTTER_XCODE_CODE_SIGN_IDENTITY-none}|${FLUTTER_XCODE_DEVELOPMENT_TEAM-none}|${XCODE_XCCONFIG_FILE-none}" >>"$LAB/asked"
[ ! -e "$LAB/build-fails" ] || { cat "$LAB/build-fails"; exit 1; }
[ ! -e "$LAB/slow" ] || sleep 3
[ ! -e "$LAB/opens-meanwhile" ] || { "$HOME/Applications/FoldBots.app/Contents/MacOS/FoldBots" >/dev/null 2>&1 & echo $! >"$LAB/opened"; sleep 1; }
[ ! -e "$LAB/comes-meanwhile" ] || ditto "$LAB/comes-meanwhile" "$HOME/Applications/FoldBots.app"
echo "signs with ${FLUTTER_XCODE_DEVELOPMENT_TEAM-}"
if [ "$2" = ios ]; then mkdir -p build/ios/iphoneos; ditto "$LAB/made/Runner.app" build/ios/iphoneos/Runner.app; exit; fi
# Over what is there, as Xcode does.
ditto "$LAB/made/FoldBots.app" build/macos/Build/Products/Profile/FoldBots.app
SDK
chmod +x "$lab/sdk/bin/flutter"

fresh() {
  rm -rf "$home" "$repo/apps/app/build" "$repo/apps/app/macos/Local.xcconfig" "$lab/asked" "$lab/build-fails" "$lab/opens-meanwhile" "$lab/opened" "$lab/installed" \
    "$lab/phone-refuses" "$lab/comes-meanwhile" "$lab/signal" "$lab/copy-differs" "$lab/slow"
  mkdir -p "$home"
  bundle "$made" new
}
status=0
trial() {
  status=0
  # shellcheck disable=SC2086 # What a case puts before the script, in words.
  HOME="$home" LAB="$lab" PATH="$lab/bin:$PATH" FOLDBOTS_FLUTTER="$lab/sdk" \
    FLUTTER_XCODE_DEVELOPMENT_TEAM=ABCDE12345 FLUTTER_XCODE_CODE_SIGN_IDENTITY="Apple Development" \
    XCODE_XCCONFIG_FILE="$lab/theirs.xcconfig" \
    ${before-} "$repo/apps/app/tool/${script:-mac_trial.sh}" "$@" >"$lab/said" 2>&1 || status=$?
}
fail() { echo "FAIL $1" >&2; sed 's/^/     /' "$lab/said" >&2; exit 1; }
says() { grep -qF -- "$1" "$lab/said" || fail "$2: it does not say \"$1\""; }
# has <version> <case>: the app that is there, and nothing beside it.
has() {
  [ "$(cat "$app/Contents/Resources/version" 2>/dev/null)" = "$1" ] || fail "$2: the app is not the $1 one"
  [ "$(ls -A "$home/Applications")" = FoldBots.app ] || fail "$2: something was left beside the app"
}

team() { mkdir -p "$home/.config/foldbots"; printf '%s\n' "${1:-ABCDE12345}" >"$home/.config/foldbots/apple-team"; chmod "${2:-600}" "$home/.config/foldbots/apple-team"; }
secret="Apple Development: Somebody (ABCDE12345) on Somebody's iPhone 00008150-001122334455667A"
# quiet <case> <log>: what went wrong is in the owner's own file, and not in what was said.
quiet() {
  [ "$status" != 0 ] || fail "$1"
  ! grep -qE 'Somebody|ABCDE12345|00008150|one-id' "$lab/said" || fail "$1: it says who or which device"
  [ "$(grep -c FAIL "$lab/said")" -eq 1 ] || fail "$1: not one line of what failed"
  says "$home/Library/Logs/FoldBots/$2" "$1"
  grep -qF "$secret" "$home/Library/Logs/FoldBots/$2" || fail "$1: the file does not have it"
  [ "$(stat -f %Lp "$home/Library/Logs/FoldBots/$2")" = 600 ] || fail "$1: others can read the file"
}

install_cases() {
  fresh
  trial
  [ "$status" = 0 ] || fail "first install"
  has new "first install"
  [ "$(cat "$lab/asked")" = "build macos --profile|-||none" ] || fail "first install: not a profile build free of the signing of the environment"
  echo "ok puts a profile build there, signed ad hoc whatever the environment says"

  fresh; bundle "$app" old
  trial
  [ "$status" = 0 ] || fail "replace"
  has new "replace"
  says "dev.foldbots.app.trial" "replace"
  echo "ok replaces the old one, and says what becomes of its login"

  # Xcode leaves in the bundle what an earlier build put there, and the seal of the new one does not have it.
  fresh; mkdir -p "$products/FoldBots.app/Contents/Resources"; touch "$products/FoldBots.app/Contents/Resources/of-before"
  trial
  [ "$status" = 0 ] || fail "after another build"
  has new "after another build"
  echo "ok takes nothing of an earlier build"

  fresh; bundle "$app" old; echo 'CODE_SIGN_IDENTITY[sdk=macosx*] = Apple Development' >"$repo/apps/app/macos/Local.xcconfig"
  trial
  [ "$status" != 0 ] || fail "a certificate in the project"
  has old "a certificate in the project"
  [ ! -e "$lab/asked" ] || fail "a certificate in the project: it built first"
  echo "ok refuses a project that names a certificate, before the build"

  fresh; bundle "$app" old; touch "$lab/build-fails"
  trial
  [ "$status" != 0 ] || fail "a build that fails"
  has old "a build that fails"
  echo "ok keeps the old one when the build fails"

  fresh; bundle "$app" old
  "$app/Contents/MacOS/FoldBots" & running=$!
  sleep 1
  trial
  [ "$status" != 0 ] || fail "running"
  has old "running"
  says "is running" "running"
  [ ! -e "$lab/asked" ] || fail "running: it built first"
  kill -0 "$running" || fail "running: it ended the app"
  kill "$running"; wait "$running" 2>/dev/null || true; running=
  echo "ok refuses while the app runs, before the build, and leaves it running"

  fresh; bundle "$app" old; touch "$lab/opens-meanwhile"
  trial
  running="$(cat "$lab/opened")"
  [ "$status" != 0 ] || fail "opened during the build"
  has old "opened during the build"
  says "is running" "opened during the build"
  kill "$running"; running=
  echo "ok refuses when the app was opened during the build"

  fresh; bundle "$app" old
  bundle "$made" new dev.foldbots.app ABCDE12345
  trial
  [ "$status" != 0 ] || fail "a team"
  has old "a team"
  says "team" "a team"
  echo "ok refuses a build that carries a team"

  fresh; bundle "$app" old; touch "$made/Contents/embedded.provisionprofile"; codesign --force --sign - "$made" 2>/dev/null
  trial
  [ "$status" != 0 ] || fail "a provisioning profile"
  has old "a provisioning profile"
  echo "ok refuses a build with a provisioning profile"

  fresh; bundle "$app" old com.example.other
  trial
  [ "$status" != 0 ] || fail "another app"
  has old "another app"
  [ ! -e "$lab/asked" ] || fail "another app: it built first"
  echo "ok leaves alone what is not a trial of FoldBots"

  fresh; bundle "$lab/comes-meanwhile" other com.example.other
  trial
  [ "$status" != 0 ] || fail "another app put there during the build"
  has other "another app put there during the build"
  says "is not a trial" "another app put there during the build"
  echo "ok leaves alone another app that was put there during the build"
}

refuse_cases() {
  fresh; team; bundle "$app" old; bundle "$made" new dev.foldbots.app ABCDE12345
  trial
  [ "$status" = 0 ] || fail "the owner's team"
  has new "the owner's team"
  [ "$(cat "$lab/asked")" = "build macos --profile|Apple Development|ABCDE12345|none" ] || fail "the owner's team: not asked for in the build"
  ! grep -q ABCDE12345 "$lab/said" || fail "the owner's team: its id was said"
  says "dev.foldbots.app.trial" "the owner's team, the first time"
  trial
  [ "$status" = 0 ] || fail "the owner's team, again"
  bundle "$made" newer dev.foldbots.app ABCDE12345
  trial
  has newer "the owner's team, a newer version"
  ! grep -q dev.foldbots.app.trial "$lab/said" || fail "the owner's team, a newer version: it says that the login may be lost"
  echo "ok signs with the team that this Mac names, never says its id, and warns only at the change of signature"

  for signed in "" ZZZZZ99999; do
    fresh; team; bundle "$app" old; bundle "$made" new dev.foldbots.app "$signed"
    trial
    [ "$status" != 0 ] || fail "signed by another"
    has old "signed by another"
  done
  echo "ok refuses a build that another team signed, or none"

  for wrong in "ABCDE12345 644" "short 600"; do
    fresh; bundle "$app" old
    # shellcheck disable=SC2086 # Two words: the line and the mode.
    team $wrong
    trial
    [ "$status" != 0 ] || fail "a team's file: $wrong"
    has old "a team's file: $wrong"
    [ ! -e "$lab/asked" ] || fail "a team's file: it built first"
  done
  echo "ok refuses a team's file that others read or that names no team, and never goes on without"

  fresh; bundle "$app" old
  "$app/Contents/MacOS/FoldBots" & running=$!
  sleep 1
  trial --beside
  [ "$status" = 0 ] || fail "beside"
  [ "$(cat "$app/Contents/Resources/version")" = old ] || fail "beside: it changed the app that runs"
  [ "$(cat "$home/Applications/FoldBots new.app/Contents/Resources/version")" = new ] || fail "beside: the new one is not there"
  kill -0 "$running" || fail "beside: it ended the app"
  kill "$running"; wait "$running" 2>/dev/null || true; running=
  trial
  [ "$status" = 0 ] || fail "after beside"
  has new "after beside"
  echo "ok leaves a new one beside an app that runs, and takes it away once the app is replaced"

  fresh; team; bundle "$app" old; bundle "$made" new dev.foldbots.app ABCDE12345
  framework "$made/Contents/Frameworks" ABCDE12345; codesign --force --sign - "$made" 2>/dev/null
  trial
  [ "$status" = 0 ] || fail "a framework of the team"
  bundle "$app" old; framework "$made/Contents/Frameworks" ZZZZZ99999; codesign --force --sign - "$made" 2>/dev/null
  trial
  [ "$status" != 0 ] || fail "a framework of another team"
  has old "a framework of another team"
  echo "ok looks at the signature of each framework too"

  fresh; bundle "$app" old; team; mv "$home/.config/foldbots/apple-team" "$home/elsewhere"
  ln -s "$home/elsewhere" "$home/.config/foldbots/apple-team"
  chmod -h 600 "$home/.config/foldbots/apple-team"
  trial
  [ "$status" != 0 ] && [ ! -e "$lab/asked" ] || fail "a team's file that is a link"
  has old "a team's file that is a link"
  echo "ok refuses a team's file that is a link"

  fresh; bundle "$app" old; touch "$made/Contents/Resources/after-the-seal"
  trial
  [ "$status" != 0 ] || fail "a broken seal"
  has old "a broken seal"
  fresh; bundle "$app" old; touch "$lab/copy-differs"
  trial
  [ "$status" != 0 ] || fail "a copy that is not the build"
  has old "a copy that is not the build"
  echo "ok checks the very copy that it installs"
}

moves_cases() {
  fresh; bundle "$app" old; touch "$lab/slow"
  trial & first=$!
  for _ in $(seq 50); do [ ! -e "$lab/asked" ] || break; sleep 0.1; done
  cp "$lab/said" "$lab/said-first" 2>/dev/null || true
  if HOME="$home" LAB="$lab" PATH="$lab/bin:$PATH" FOLDBOTS_FLUTTER="$lab/sdk" "$repo/apps/app/tool/mac_trial.sh" >"$lab/second" 2>&1; then
    fail "two at once: the second went on"
  fi
  grep -qF "$home/Applications/.foldbots-trial.lock" "$lab/second" || fail "two at once: the second does not name the lock"
  wait "$first"
  has new "two at once"
  [ "$(wc -l <"$lab/asked")" -eq 1 ] || fail "two at once: both built"
  echo "ok one run at a time"

  fresh; bundle "$app" old; echo TERM >"$lab/signal"
  trial
  [ "$status" != 0 ] || fail "ended between the moves"
  has old "ended between the moves"
  for which in "" --beside; do
    fresh; bundle "$app" old; bundle "$home/Applications/FoldBots new.app" old-beside; echo KILL >"$lab/signal"
    gone="$app"; [ -z "$which" ] || gone="$home/Applications/FoldBots new.app"
    trial ${which:+"$which"} 2>/dev/null
    [ ! -e "$gone" ] || fail "killed between the moves: the case did not come about"
    rm "$lab/signal"; touch "$lab/build-fails"
    trial
    says "put back $gone" "killed between the moves"
    [ "$(cat "$app/Contents/Resources/version")" = old ] || fail "killed between the moves: the app is not back"
    [ "$(cat "$home/Applications/FoldBots new.app/Contents/Resources/version")" = old-beside ] || fail "killed between the moves: the one beside is not back"
    [ "$(find "$home/Applications" -maxdepth 1 -name '.*' | wc -l)" -eq 0 ] || fail "killed between the moves: something was left"
  done
  echo "ok puts the old app back after a signal, and in the next run after a kill"

  fresh; bundle "$app" old
  "$app/Contents/MacOS/FoldBots" & running=$!
  sleep 1
  before="sandbox-exec -f $lab/no-lsof.sb"
  printf '(version 1)(allow default)(deny process-exec (literal "/usr/sbin/lsof"))' >"$lab/no-lsof.sb"
  trial
  before=
  [ "$status" != 0 ] || fail "no lsof"
  has old "no lsof"
  [ ! -e "$lab/asked" ] || fail "no lsof: it built first"
  kill "$running"; wait "$running" 2>/dev/null || true; running=
  echo "ok stops when it cannot tell whether the app runs"

  fresh; bundle "$app" old; bundle "$new" old-beside
  "$new/Contents/MacOS/FoldBots" & running=$!
  sleep 1
  trial --beside
  [ "$status" != 0 ] || fail "the one beside runs"
  trial
  [ "$status" = 0 ] || fail "the one beside runs: the plain run"
  [ "$(cat "$new/Contents/Resources/version" 2>/dev/null)" = old-beside ] || fail "the one beside runs: it was taken away"
  kill "$running"; wait "$running" 2>/dev/null || true; running=
  fresh; bundle "$new" theirs com.example.other
  trial
  [ "$status" = 0 ] || fail "another app beside"
  [ "$(cat "$new/Contents/Resources/version" 2>/dev/null)" = theirs ] || fail "another app beside: it was taken away"
  echo "ok takes away what is beside only when it is a trial that does not run"

  fresh; team; bundle "$app" old; printf '%s\n' "$secret" >"$lab/build-fails"
  trial
  quiet "what a build says" mac_trial.log
  has old "what a build says"
  echo "ok says nothing of what a build that failed says, but where to read it"
}

swap_cases() {
  swaps() { [ ! -e "$lab/asked" ] || fail "$1: it built"; }
  fresh; team; bundle "$app" old; bundle "$new" waiting dev.foldbots.app ABCDE12345
  trial --swap
  [ "$status" = 0 ] || fail "swap"
  has waiting "swap"
  swaps "swap"
  fresh; bundle "$new" waiting
  trial --swap
  [ "$status" = 0 ] || fail "swap with no app there"
  has waiting "swap with no app there"
  echo "ok --swap puts the one beside in the place of the app, and builds nothing"

  # What each case has beside the app, and the app stays the old one.
  kept_by_swap() {
    [ "$status" != 0 ] || fail "$1"
    [ "$(cat "$app/Contents/Resources/version")" = old ] || fail "$1: the app was replaced"
    swaps "$1"
  }
  fresh; bundle "$app" old
  trial --swap
  kept_by_swap "swap with nothing beside"
  bundle "$new" theirs com.example.other
  trial --swap
  kept_by_swap "swap with another app beside"
  [ -e "$new" ] || fail "swap with another app beside: it was taken away"
  bundle "$new" waiting; touch "$new/Contents/Resources/after-the-seal"
  trial --swap
  kept_by_swap "swap with a broken seal"
  bundle "$new" waiting; touch "$new/Contents/embedded.provisionprofile"; codesign --force --sign - "$new" 2>/dev/null
  trial --swap
  kept_by_swap "swap with a provisioning profile"
  team; bundle "$new" waiting
  trial --swap
  kept_by_swap "swap with one that the team did not sign"
  echo "ok --swap refuses what a plain run would not install"

  for open in "$app" "$new"; do
    fresh; bundle "$app" old; bundle "$new" waiting
    "$open/Contents/MacOS/FoldBots" & running=$!
    sleep 1
    trial --swap
    kept_by_swap "swap while one runs"
    [ "$status" = 75 ] || fail "swap while one runs: it does not say that it is only not now"
    kill -0 "$running" || fail "swap while one runs: it ended the app"
    kill "$running"; wait "$running" 2>/dev/null || true; running=
  done
  echo "ok --swap waits for both apps to be closed"

  for signal in TERM KILL; do
    fresh; bundle "$app" old; bundle "$new" waiting; echo "$signal" >"$lab/signal"
    trial --swap 2>/dev/null
    [ "$status" != 0 ] || fail "swap ended by $signal"
    rm "$lab/signal"
    if [ "$signal" = KILL ]; then
      [ ! -e "$app" ] || fail "swap ended by $signal: the case did not come about"
      touch "$lab/build-fails"
      trial
      says "put back" "swap ended by $signal"
    fi
    [ "$(cat "$app/Contents/Resources/version")" = old ] || fail "swap ended by $signal: the old app is not back"
    [ "$(cat "$new/Contents/Resources/version")" = waiting ] || fail "swap ended by $signal: the one beside is gone"
    [ "$(find "$home/Applications" -maxdepth 1 -name '.*' | wc -l)" -eq 0 ] || fail "swap ended by $signal: something was left"
  done
  echo "ok --swap is undone after a signal, and after a kill"

  held="$home/Applications/.foldbots-trial.lock"
  # Of a process that is not there, of one that is another program, and a folder, which an older version made.
  for whose in 999999 1 folder; do
    fresh; bundle "$app" old; mkdir -p "$home/Applications"
    if [ "$whose" = folder ]; then mkdir "$held"; else ln -s "$whose" "$held"; fi
    # One that was killed while it took over a lock.
    [ "$whose" != 1 ] || { ln -s 999998 "$held.taking"; trial; [ "$status" = 75 ] || fail "a lock of $whose, half taken over"; }
    trial
    [ "$status" = 0 ] || fail "a lock of $whose"
    has new "a lock of $whose"
  done
  echo "ok takes over a lock that nobody has"

  # Another run, of either script and any checkout. An older version says nothing in its lock.
  printf '#!/bin/bash\nsleep 60; true\n' >"$lab/iphone_trial.sh"
  /bin/bash "$lab/iphone_trial.sh" & running=$!
  for whose in "$running" folder; do
    fresh; bundle "$app" old
    if [ "$whose" = folder ]; then mkdir "$held"; else ln -s "$whose" "$held"; fi
    trial
    [ "$status" = 75 ] && [ ! -e "$lab/asked" ] || fail "a lock that somebody has"
    says "another run" "a lock that somebody has"
    [ -L "$held" ] || [ -d "$held" ] || fail "a lock that somebody has: it was taken away"
  done
  pkill -P "$running" || true; wait "$running" 2>/dev/null || true; running=
  echo "ok leaves a lock that another run has"

  for _ in 1 2 3; do
    fresh; bundle "$app" old; ln -s 999999 "$held"; touch "$lab/slow"
    tries=()
    for one in 1 2 3 4; do
      (HOME="$home" LAB="$lab" PATH="$lab/bin:$PATH" FOLDBOTS_FLUTTER="$lab/sdk" "$repo/apps/app/tool/mac_trial.sh" >"$lab/said-$one" 2>&1) & tries+=("$!")
    done
    went=0
    for one in "${tries[@]}"; do ! wait "$one" || went=$((went + 1)); done
    [ "$went" = 1 ] && [ "$(wc -l <"$lab/asked")" -eq 1 ] || fail "four that find a lock of nobody: $went went on"
    has new "four that find a lock of nobody"
  done
  echo "ok of those that find a lock of nobody at once, one has it"
}

iphone_cases() {
  script=iphone_trial.sh
  phone() { printf '{"identifier":"%s","hardwareProperties":{"reality":"physical","deviceType":"iPhone","marketingName":"%s"},"connectionProperties":{"pairingState":"%s"}}' "$@"; }
  devices() { (IFS=,; printf '{"result":{"devices":[%s]}}' "$*") >"$lab/devices"; }
  runner() {
    bundle "$lab/flat" new
    rm -rf "$lab/made/Runner.app"; mkdir -p "$lab/made/Runner.app"
    cp "$lab/program" "$lab/made/Runner.app/FoldBots"
    cp "$lab/flat/Contents/Info.plist" "$lab/made/Runner.app/"
    printf '%s' "$1" >"$lab/made/Runner.app/team"
    codesign --force --sign - "$lab/made/Runner.app" 2>/dev/null
  }

  fresh; team; runner ABCDE12345; devices "$(phone one "iPhone 17" paired)" "$(phone two "iPhone 11" unpaired)"
  trial
  [ "$status" = 0 ] || fail "iphone"
  grep -q -- "--device one .*/Runner.app" "$lab/installed" || fail "iphone: not installed on the paired one"
  [ "$(cat "$lab/asked")" = "build ios --release|none|ABCDE12345|none" ] || fail "iphone: not a release build of the team"
  ! grep -q ABCDE12345 "$lab/said" || fail "iphone: the team's id was said"
  echo "ok puts a release build of the team on the one paired iPhone"

  fresh; team; devices "$(phone one "iPhone 17" paired)" "$(phone two "iPhone 11" paired)"
  trial
  [ "$status" != 0 ] && [ ! -e "$lab/asked" ] || fail "two iphones"
  says "iPhone 17, iPhone 11" "two iphones"
  trial "iPhone 11"
  [ "$status" = 0 ] || fail "two iphones, one named"
  grep -q -- "--device two " "$lab/installed" || fail "two iphones: not the named one"
  echo "ok never chooses among iPhones"

  fresh; team; runner ZZZZZ99999; devices "$(phone one "iPhone 17" paired)"
  trial
  [ "$status" != 0 ] && [ ! -e "$lab/installed" ] || fail "iphone, another team"
  fresh
  trial
  [ "$status" != 0 ] && [ ! -e "$lab/asked" ] || fail "iphone, no team"
  echo "ok puts nothing on an iPhone that the owner's team did not sign"

  fresh; team; runner ABCDE12345; devices "$(phone one "iPhone 17" paired)"; framework "$lab/made/Runner.app/Frameworks" ABCDE12345
  codesign --force --sign - "$lab/made/Runner.app" 2>/dev/null
  trial
  [ "$status" = 0 ] || fail "iphone, a framework of the team"
  rm "$lab/installed"; framework "$lab/made/Runner.app/Frameworks" ZZZZZ99999
  codesign --force --sign - "$lab/made/Runner.app" 2>/dev/null
  trial
  [ "$status" != 0 ] && [ ! -e "$lab/installed" ] || fail "iphone, a framework of another team"
  fresh; team; runner ABCDE12345; touch "$lab/made/Runner.app/after-the-seal"
  trial
  [ "$status" != 0 ] && [ ! -e "$lab/installed" ] || fail "iphone, a broken seal"
  echo "ok puts nothing on an iPhone with a framework of another or a broken seal"

  fresh; team; runner ABCDE12345; devices "$(phone one-id "iPhone 17" paired)"; printf 'one-id %s\n' "$secret" >"$lab/phone-refuses"
  trial
  quiet "what the iPhone says" iphone_trial.log
  fresh; team; printf '%s\n' "$secret" >"$lab/build-fails"
  trial
  quiet "what an iPhone build says" iphone_trial.log
  echo "ok says nothing of what the iPhone or its build says, but where to read it"

  fresh; team; devices "$(phone one "iPhone 17" paired)" "$(phone two "iPhone 17" paired)"
  trial "iPhone 17"
  [ "$status" != 0 ] && [ ! -e "$lab/asked" ] || fail "two of one model"
  says "unpair one" "two of one model"
  echo "ok says what to do with two iPhones of one model"
}

case "$1" in
  install | refuse | moves | swap | iphone) "$1_cases" ;;
  *) echo "FAIL there is no part $1" >&2; exit 1 ;;
esac

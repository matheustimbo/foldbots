#!/usr/bin/env bash
# The cases of tool/mac_trial.sh, on a Mac: what it refuses, keeps and replaces. The Flutter is a stand-in that makes a
# small signed bundle, and the home is a temporary one: the owner's app, login keychain and certificates have no part in it.
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname)" = Darwin ] || { echo "FAIL this needs a Mac: it signs and replaces a Mac app" >&2; exit 1; }
command -v cc >/dev/null || { echo "FAIL this needs a C compiler: xcode-select --install" >&2; exit 1; }

lab="$(cd "$(mktemp -d)" && pwd -P)"
running=
trap '[ -z "$running" ] || kill "$running" 2>/dev/null || true; rm -rf "$lab"' EXIT
pinned="$(sed -n 's/.*"flutter": *"\([^"]*\)".*/\1/p' ../../.fvmrc)"
home="$lab/home"
app="$home/Applications/FoldBots.app"
made="$lab/made/FoldBots.app"
mkdir -p "$lab/sdk/bin/cache" "$lab/bin"
printf '{"frameworkVersion": "%s"}\n' "$pinned" >"$lab/sdk/bin/cache/flutter.version.json"
printf '#include <unistd.h>\nint main(void) { sleep(60); return 0; }\n' >"$lab/main.c"
cc -o "$lab/program" "$lab/main.c"

# bundle <folder> <what is in it> [<identifier>]
bundle() {
  rm -rf "$1"
  mkdir -p "$1/Contents/MacOS" "$1/Contents/Resources"
  cp "$lab/program" "$1/Contents/MacOS/FoldBots"
  printf '%s' "$2" >"$1/Contents/Resources/version"
  plutil -create xml1 "$1/Contents/Info.plist"
  plutil -insert CFBundleIdentifier -string "${3:-dev.foldbots.app}" "$1/Contents/Info.plist"
  plutil -insert CFBundleExecutable -string FoldBots "$1/Contents/Info.plist"
  plutil -insert CFBundlePackageType -string APPL "$1/Contents/Info.plist"
  codesign --force --sign - "$1" 2>/dev/null
}

# It gives the bundle of the case, and keeps what it was asked and the signing that it was given.
cat >"$lab/sdk/bin/flutter" <<'SDK'
#!/usr/bin/env bash
set -eu
echo "$*|${FLUTTER_XCODE_CODE_SIGN_IDENTITY-none}|${FLUTTER_XCODE_DEVELOPMENT_TEAM-none}" >>"$LAB/asked"
[ ! -e "$LAB/build-fails" ] || exit 1
[ ! -e "$LAB/opens-meanwhile" ] || { "$HOME/Applications/FoldBots.app/Contents/MacOS/FoldBots" >/dev/null 2>&1 & echo $! >"$LAB/opened"; sleep 1; }
rm -rf "$FOLDBOTS_MAC_BUILD"
mkdir -p "$(dirname "$FOLDBOTS_MAC_BUILD")"
ditto "$LAB/made/FoldBots.app" "$FOLDBOTS_MAC_BUILD"
SDK
chmod +x "$lab/sdk/bin/flutter"

fresh() {
  rm -rf "$home" "$lab/asked" "$lab/build-fails" "$lab/opens-meanwhile" "$lab/opened" "$lab/bin/codesign"
  mkdir -p "$home"
  bundle "$made" new
}
status=0
trial() {
  status=0
  HOME="$home" LAB="$lab" PATH="$lab/bin:$PATH" FOLDBOTS_FLUTTER="$lab/sdk" FOLDBOTS_MAC_BUILD="$lab/out/FoldBots.app" \
    FLUTTER_XCODE_DEVELOPMENT_TEAM=ABCDE12345 tool/mac_trial.sh >"$lab/said" 2>&1 || status=$?
}
fail() { echo "FAIL $1" >&2; sed 's/^/     /' "$lab/said" >&2; exit 1; }
says() { grep -qF -- "$1" "$lab/said" || fail "$2: it does not say \"$1\""; }
# has <version> <case>: the app that is there, and nothing beside it.
has() {
  [ "$(cat "$app/Contents/Resources/version" 2>/dev/null)" = "$1" ] || fail "$2: the app is not the $1 one"
  [ "$(ls -A "$home/Applications")" = FoldBots.app ] || fail "$2: something was left beside the app"
}

fresh
trial
[ "$status" = 0 ] || fail "first install"
has new "first install"
[ "$(cat "$lab/asked")" = "build macos --profile|-|" ] || fail "first install: not a profile build signed ad hoc with no team"
echo "ok puts a profile build there, signed ad hoc whatever the environment says"

fresh; bundle "$app" old
trial
[ "$status" = 0 ] || fail "replace"
has new "replace"
says "dev.foldbots.app.trial" "replace"
echo "ok replaces the old one, and says what becomes of its login"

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
cat >"$lab/bin/codesign" <<'SIGN'
#!/usr/bin/env bash
case "$*" in
  *-d*"$FOLDBOTS_MAC_BUILD"*) printf 'Signature size=9000\nTeamIdentifier=ABCDE12345\n' >&2 ;;
  *) exec /usr/bin/codesign "$@" ;;
esac
SIGN
chmod +x "$lab/bin/codesign"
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

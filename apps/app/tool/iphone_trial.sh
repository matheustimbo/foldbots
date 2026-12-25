#!/usr/bin/env bash
# The iPhone app to try, built from this checkout and put on the owner's own iPhone, by cable or by the network.
#
#   git pull && apps/app/tool/iphone_trial.sh                the one iPhone that is paired with this Mac
#   apps/app/tool/iphone_trial.sh "iPhone 17"                that model, when there are more
#
# It is a release build, signed for development by the team that this Mac names (tool/apple.sh). Xcode has to be signed in
# to that team, and registers the app and the iPhone there. What the app kept on the iPhone stays.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/apple.sh
[ "$(uname)" = Darwin ] || stop "this builds the iPhone app, and needs a Mac"
[ "$#" -le 1 ] || stop "it takes nothing, or the model of the iPhone"
read_apple_team
[ -n "$apple_team" ] || stop "an iPhone takes only an app that a team signed. Put the id of yours in $apple_team_file (mode 600)"

take_lock
lab="$(mktemp -d)"
clean_up() { rm -rf "$lab"; }
xcrun devicectl list devices --json-output "$lab/devices" >/dev/null 2>&1 || stop "Xcode did not list the devices: xcrun devicectl list devices"
# The model alone is said, and never what identifies the iPhone.
device="$(python3 -I - "$lab/devices" "${1-}" <<'PY'
import json, sys
found = []
for one in json.load(open(sys.argv[1]))["result"]["devices"]:
    hard = one.get("hardwareProperties", {})
    if hard.get("reality") != "physical" or hard.get("deviceType") != "iPhone":
        continue
    if one.get("connectionProperties", {}).get("pairingState") != "paired":
        continue
    if sys.argv[2] in ("", hard.get("marketingName")):
        found.append((hard.get("marketingName"), one["identifier"]))
if len(found) != 1:
    names = ", ".join(str(name) for name, _ in found) or "none"
    sys.exit("FAIL one paired iPhone is needed, and there are %d: %s. Pair one, or name the model of one. With two of the same "
             "model, unpair one in Xcode, or use the other's model" % (len(found), names))
print(found[0][1])
PY
)"

source tool/flutter.sh
built="$PWD/build/ios/iphoneos/Runner.app"
rm -rf "$built" build/ios/Release-iphoneos
export FLUTTER_XCODE_DEVELOPMENT_TEAM="$apple_team"
echo "== building, which takes a minute or more"
quietly "the build failed, and nothing was installed" nice -n 10 flutter build ios --release
new="$lab/Runner.app"
quietly "the build could not be copied" ditto "$built" "$new"
check_signed "$apple_team" "$new"
quietly "the iPhone did not take it. It has to be unlocked, near this Mac or in its network, with Developer Mode on" \
  xcrun devicectl device install app --device "$device" "$new"
changes=
[ -z "$(git status --porcelain 2>/dev/null)" ] || changes=", with changes that are not committed"
echo "ok the iPhone has $(git log -1 --format='%h %s')$changes"

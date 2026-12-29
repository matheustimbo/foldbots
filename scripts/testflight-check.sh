#!/usr/bin/env bash
# The cases of scripts/testflight-*.sh and .py, on Linux, with stand-ins for GitHub and for Apple's tools. What only a Mac
# and Apple can say, it does not say: docs/testflight.md has the list. No secret, no network, one minute at most.
set -euo pipefail
cd "$(dirname "$0")/.."
here="$PWD/scripts"
lab="$(mktemp -d)"
trap 'rm -rf "${lab:?}"' EXIT
failed=0
fail() { echo "FAIL $1" >&2; failed=1; }
# same <what> <want> <got>
same() { [ "$2" = "$3" ] || fail "$1: '$3', not '$2'"; }
# refuses <what> <word of the reason> <command...>
refuses() {
  local what="$1" word="$2" said
  shift 2
  if said="$("$@" 2>&1 </dev/null)"; then fail "$what was taken"; elif ! grep -qF -- "$word" <<<"$said"; then fail "$what: said '$said', not '$word'"; fi
}
for tool in jq openssl python3 git zip unzip; do command -v "$tool" >/dev/null || { echo "FAIL $tool is missing: sudo apt-get install $tool" >&2; exit 1; }; done

### The build number

higher() { python3 -I -c 'import sys; a, b = ([int(x) for x in one.split(".")] for one in sys.argv[1:]); sys.exit(a >= b)' "$1" "$2"; }
before=20251231.2359
for time in 20260101.0000 20260101.0009 20260101.0010 20260101.0905 20260101.1000 20260101.2359 20260102.0000 20261231.0100; do
  number="$("$here/testflight-number.sh" "$time")"
  higher "$before" "$number" || fail "build $number is not higher than $before"
  [[ "$number" =~ ^[1-9][0-9]*\.(0|[1-9][0-9]*)$ ]] || fail "build $number is not two whole numbers"
  before="$number"
done
higher 20261228.0 "$("$here/testflight-number.sh")" || fail "the number of now is lower than one of before"
refuses "a time with letters" "not a time" "$here/testflight-number.sh" now

### Whether there is something to send

git init -q --bare "$lab/origin"
git clone -q "$lab/origin" "$lab/clone" 2>/dev/null
(
  cd "$lab/clone"
  git checkout -q -b main
  git config user.name x && git config user.email x@example.invalid && git config commit.gpgsign false
  mkdir -p scripts apps/app/lib crates
  cp "$here/testflight-due.sh" "$here/ci-areas.sh" scripts/
)
# commit <path>: a commit that changes it. Prints its id.
commit() {
  (cd "$lab/clone" && mkdir -p "$(dirname "$1")" && echo "$RANDOM$RANDOM" >>"$1" && git add -A && git commit -qm x && git push -q origin main 2>/dev/null && git rev-parse HEAD)
}
mkdir "$lab/gh"
cat >"$lab/gh/gh" <<'STAND'
#!/usr/bin/env bash
# GitHub's answers, from files. It takes: api <path> --jq <filter>
set -euo pipefail
case "$2" in
  */testflight.yml/runs\?*) file=runs ;;
  */jobs\?*) run="${2%/jobs*}" file="jobs-${run##*/}" ;;
  *) echo "nothing at $2" >&2; exit 1 ;;
esac
[ -e "$GH_LAB/$file" ] || exit 1
jq -r "$4" "$GH_LAB/$file"
STAND
chmod +x "$lab/gh/gh"
runs='[]'
# ran <id> <event> <commit> <how the step of sending ended>
ran() {
  runs="$(jq -c --argjson id "$1" --arg event "$2" --arg title "TestFlight $3" '[{id: $id, event: $event, display_title: $title}] + .' <<<"$runs")"
  jq -n --argjson runs "$runs" '{workflow_runs: $runs}' >"$lab/gh/runs"
  jq -n --arg how "$4" '{jobs: [{steps: null}, {steps: [{name: "Sign", conclusion: "success"}, {name: "Send to TestFlight", conclusion: $how}]}]}' >"$lab/gh/jobs-$1"
}
# due <what> <want> <commit> [VARIABLE=value...]
due() {
  local what="$1" want="$2" at="$3" got
  shift 3
  got="$(cd "$lab/clone" && env GH_LAB="$lab/gh" PATH="$lab/gh:$PATH" GITHUB_REPOSITORY=x/y GITHUB_RUN_ATTEMPT=1 "$@" scripts/testflight-due.sh "$at" 2>/dev/null)" || got=error
  same "$what" "$want" "$got"
}
first="$(commit apps/app/lib/main.dart)"
due "GitHub that does not answer" error "$first"
echo '{"workflow_runs": []}' >"$lab/gh/runs"
due "the first build" due=true "$first"
ran 1 workflow_run "$first" success
due "the same commit again" due=false "$first"
due "the same commit, by hand" due=true "$first" BY_HAND=true
other="$(commit crates/a.rs)"
due "a merge that leaves the app alone" due=false "$other"
app="$(commit apps/app/lib/a.dart)"
later="$(commit crates/b.rs)"
due "a merge whose CI was stopped goes with the next" due=true "$later"
ran 2 workflow_run "$later" skipped
ran 3 workflow_dispatch "$later" failure
ran 4 pull_request "$later" success
due "a run that did not send counts for nothing" due=true "$later"
due "an app that is as new as main's" due=true "$app" NEWEST_ONLY=true
newest="$(commit packages/foldies_flutter/lib/a.dart)"
due "a merge that another followed, before its build" due=false "$app" NEWEST_ONLY=true
due "the same, once it is built" due=true "$app"
due "an old run that is started again" due=false "$app" GITHUB_RUN_ATTEMPT=2
due "an old run by hand that is started again" due=false "$app" GITHUB_RUN_ATTEMPT=2 BY_HAND=true
ran 5 workflow_dispatch "$newest" success
due "a commit older than the one that is there" due=false "$app"
due "the same by hand" due=false "$app" BY_HAND=true
due "the newest again" due=false "$newest"
rm "$lab/gh/jobs-5"
due "a run whose jobs GitHub does not give" error "$newest"
ran 6 workflow_dispatch "$newest" success
due "the newest by hand, now that GitHub answers" due=true "$newest" BY_HAND=true
stray="$(cd "$lab/clone" && git checkout -q -b stray && echo x >stray && git add -A && git commit -qm x && git rev-parse HEAD && git checkout -q main)"
due "a commit that is not of main" error "$stray" BY_HAND=true

# The step of the workflow that comes before any script of the commit, as it is written there.
python3 -I - "$lab/proof.sh" <<'PY' || failed=1
import pathlib, re, sys, textwrap
flow = pathlib.Path(".github/workflows/testflight.yml").read_text()
steps = re.findall(r"      - name: The commit is of main\n(?:        .*\n)*?        run: \|\n((?:          .*\n)+)", flow)
if len(steps) != 2 or steps[0] != steps[1]:
    sys.exit("FAIL testflight.yml has to prove that the commit is of main in both jobs, and in the same way")
pathlib.Path(sys.argv[1]).write_text(textwrap.dedent(steps[0]))
PY
# proves <commit>: what the step says of a checkout of that commit.
proves() { (cd "$lab/clone" && git checkout -q --detach "$1" && COMMIT="$1" bash -eo pipefail "$lab/proof.sh" >/dev/null 2>&1 && echo yes || echo no); }
if [ -f "$lab/proof.sh" ]; then # without it the case above failed already
  same "whether the newest of main is of main" yes "$(proves "$newest")"
  same "whether an older one is of main" yes "$(proves "$first")"
  same "whether a stray one is of main" no "$(proves "$stray")"
  # A tag may have the name of the branch, and its pushes say so in the same field.
  (cd "$lab/clone" && git tag main "$stray" && git push -q origin refs/tags/main)
  same "whether a stray one is of main, with a tag of that name" no "$(proves "$stray")"
  due "a stray commit under a tag called main" error "$stray" BY_HAND=true
  same "whether anything is taken while such a tag is there" no "$(proves "$newest")"
  (cd "$lab/clone" && git push -q origin :refs/tags/main && git tag -d main >/dev/null && git checkout -q main)
fi

### What Apple gives, made up here

team=AB12CD34EF
owner="Made Up Company"
apple="$lab/apple"
mkdir "$apple"
# certificate <name> <subject> [<request>]: a certificate, of the key of the request or of its own.
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$apple/ca.key" -out "$apple/ca.pem" -subj "/CN=Made Up CA" -days 30 2>/dev/null
certificate() {
  [ -n "${3-}" ] || openssl req -new -newkey rsa:2048 -nodes -keyout "$apple/$1.key" -out "$apple/$1.csr" -subj "/CN=x" 2>/dev/null
  openssl x509 -req -in "${3:-$apple/$1.csr}" -CA "$apple/ca.pem" -CAkey "$apple/ca.key" -CAcreateserial -days 30 -subj "$2" -outform DER -out "$apple/$1.cer" 2>/dev/null
}
# profile <name> <certificate> [<python that changes p>]
profile() {
  python3 -I - "$apple/$2.cer" "$team" "$owner" "${3-}" >"$apple/$1.plist" <<'PY'
import datetime, plistlib, sys
cer, team, owner, change = sys.argv[1:]
p = {"Name": "FoldBots store", "UUID": "01234567-89ab-cdef-0123-456789abcdef", "TeamName": owner, "TeamIdentifier": [team],
     "ExpirationDate": datetime.datetime.now() + datetime.timedelta(days=300), "DeveloperCertificates": [open(cer, "rb").read()],
     "Entitlements": {"application-identifier": team + ".dev.foldbots.app", "com.apple.developer.team-identifier": team,
                      "beta-reports-active": True, "get-task-allow": False, "keychain-access-groups": [team + ".*", "com.apple.token"]}}
exec(change)
sys.stdout.buffer.write(plistlib.dumps(p))
PY
  openssl smime -sign -nodetach -binary -in "$apple/$1.plist" -signer "$apple/ca.pem" -inkey "$apple/ca.key" -outform DER -out "$apple/$1.mobileprovision" 2>/dev/null
}
subject="/CN=Apple Distribution: $owner ($team)/OU=$team/O=$owner"

### The profile

certificate ours "$subject"
profile good ours
mkdir "$lab/profile"
said="$(python3 -I "$here/testflight-profile.py" "$lab/profile" <"$apple/good.plist" 2>&1)" || fail "a good profile was refused: $said"
same "what a good profile says" "" "$said"
same "the entitlements" "application-identifier beta-reports-active com.apple.developer.team-identifier get-task-allow" \
  "$(python3 -I -c 'import plistlib, sys; print(*sorted(plistlib.load(open(sys.argv[1], "rb"))))' "$lab/profile/entitlements.plist")"
same "whether Xcode may ask for another number" False \
  "$(python3 -I -c 'import plistlib, sys; print(plistlib.load(open(sys.argv[1], "rb"))["manageAppVersionAndBuildNumber"])' "$lab/profile/options.plist")"
bad() {
  profile bad ours "$3"
  # shellcheck disable=SC2016 # the inner shell expands them
  refuses "a profile $1" "$2" sh -c 'exec python3 -I "$1" <"$2"' x "$here/testflight-profile.py" "$apple/bad.plist"
}
bad "of another app" "of another app" 'p["Entitlements"]["application-identifier"] = team + ".com.example.other"'
bad "of every app" "of another app" 'p["Entitlements"]["application-identifier"] = team + ".*"'
bad "for some devices" "of the kind App Store Connect" 'p["ProvisionedDevices"] = ["x"]'
bad "for development" "of the kind App Store Connect" 'p["Entitlements"]["get-task-allow"] = True'
bad "that expired" "has expired" 'p["ExpirationDate"] = datetime.datetime(2020, 1, 1)'
bad "without TestFlight" "not for TestFlight" 'del p["Entitlements"]["beta-reports-active"]'

### What a log may show

cat >"$lab/said" <<SAID
Uploading 3 files
ERROR: "$owner" ($team) has no access, says someone@example.com, key 9Z8Y7X6W5V
error: No signing certificate "iOS Distribution" found for "Apple Distribution: Other Name (ZZ99ZZ99ZZ)"
Error ITMS-90062: the value 20261228.905 for CFBundleVersion must be higher; delivery 01234567-89AB-cdef-0123-456789abcdef
SAID
shown="$(python3 -I "$here/testflight-hide.py" "$lab/said" "$lab/profile/hidden")"
for word in "$owner" "$team" someone@ 9Z8Y7X6W5V "Other Name" ZZ99ZZ99ZZ 01234567 "3 files"; do
  if grep -qiF -- "$word" <<<"$shown"; then fail "the log shows $word"; fi
done
for word in "has no access" ITMS-90062 20261228.905; do grep -qF -- "$word" <<<"$shown" || fail "the log does not say $word"; done

### Signing and sending, with stand-ins for Apple's tools

mac="$lab/mac"
mkdir -p "$mac/bin"
cat >"$mac/bin/security" <<'STAND'
#!/usr/bin/env bash
set -euo pipefail
echo "security $1" >>"$MAC_LAB/did"
last="${*: -1}"
case "$1" in
  cms) openssl smime -verify -noverify -inform DER -in "$4" 2>/dev/null ;;
  create-keychain) : >"$last" ;;
  import)
    openssl pkcs12 -in "$2" -nokeys -passin "pass:$8" 2>/dev/null | openssl x509 -outform DER >"$MAC_LAB/imported" ;;
  find-identity) printf '  1) %s "Apple Distribution: Made Up Company (AB12CD34EF)"\n' "$(sha1sum "$MAC_LAB/imported" | cut -d' ' -f1 | tr a-f A-F)" ;;
  delete-keychain) rm "$last" ;;
esac
STAND
cat >"$mac/bin/codesign" <<'STAND'
#!/usr/bin/env bash
# The signature is a file beside what is signed.
set -euo pipefail
last="${*: -1}"
echo "codesign $1 $(basename "$last")" >>"$MAC_LAB/did"
case "$1" in
  --force)
    while [ "$#" -gt 1 ]; do [ "$1" != --entitlements ] || cat "$2" >"$last/signed"; shift; done
    [ "${MAC_LOSES-}" != entitlements ] || printf '<plist version="1.0"><dict/></plist>' >"$last/signed" ;;
  -d) cat "$last/signed" ;;
esac
STAND
cat >"$mac/bin/xcodebuild" <<'STAND'
#!/usr/bin/env bash
set -euo pipefail
echo "xcodebuild" >>"$MAC_LAB/did"
[ "${MAC_LOSES-}" != export ] || { echo 'error: exportArchive No profiles for team AB12CD34EF of Made Up Company'; exit 70; }
[ -f "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/foldbots-testflight.mobileprovision" ]
mkdir -p "$5/Payload" && cp -R "$3/Products/Applications/Runner.app" "$5/Payload/"
(cd "$5" && zip -qr app.ipa Payload && rm -r Payload)
STAND
cat >"$mac/bin/xcrun" <<'STAND'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >"$MAC_LAB/sent"
ls "$API_PRIVATE_KEYS_DIR" >"$MAC_LAB/keys"
case "${MAC_LOSES-}" in
  upload) echo "ERROR: Made Up Company AB12CD34EF cannot do this ITMS-90000"; exit 1 ;;
  quiet) echo "UPLOAD FAILED with 1 error"; exit 0 ;;
  *) echo "UPLOAD SUCCEEDED with no errors" ;;
esac
STAND
chmod +x "$mac/bin/"*
# archive: an app as Flutter leaves it, unsigned.
archive() {
  rm -rf "${lab:?}/archive"
  local app="$lab/archive/Products/Applications/Runner.app"
  mkdir -p "$app/Frameworks/Flutter.framework" "$app/Frameworks/App.framework"
  touch "$app/Assets.car" "$app/Frameworks/Flutter.framework/PrivacyInfo.xcprivacy"
  python3 -I - apps/app/ios/Runner/Info.plist "$app/Info.plist" "$lab/archive/Info.plist" <<'PY'
import plistlib, sys
info = plistlib.load(open(sys.argv[1], "rb"))
# What Xcode fills in.
info.update(CFBundleIdentifier="dev.foldbots.app", CFBundleShortVersionString="0.1.0", CFBundleVersion="1", UIDeviceFamily=[1, 2], DTSDKName="iphoneos26.5")
plistlib.dump(info, open(sys.argv[2], "wb"), fmt=plistlib.FMT_BINARY)
plistlib.dump({"ApplicationProperties": {"ApplicationPath": "Applications/Runner.app", "CFBundleIdentifier": "dev.foldbots.app", "CFBundleVersion": "1"}}, open(sys.argv[3], "wb"))
PY
  chmod -R u=rwX,go=rX "$lab/archive"
}
runner=(env MAC_LAB="$mac" PATH="$mac/bin:$PATH" HOME="$mac/home" RUNNER_TEMP="$mac/temp" GITHUB_ACTIONS= GITHUB_STEP_SUMMARY=)
mkdir -p "$mac/home" "$mac/temp"
openssl pkcs12 -export -inkey "$apple/ours.key" -in <(openssl x509 -inform DER -in "$apple/ours.cer") -passout pass:made-up -out "$apple/ours.p12"
signing=(IOS_CERTIFICATE_P12="$(base64 -w0 "$apple/ours.p12")" IOS_CERTIFICATE_PASSWORD=made-up IOS_PROFILE="$(base64 -w0 "$apple/good.mobileprovision")")
profiles="$mac/home/Library/Developer/Xcode/UserData/Provisioning Profiles"
nothing_secret() {
  [ -z "$(ls -A "$profiles" 2>/dev/null)" ] || fail "$1: the profile is still there"
  [ -z "$(find "$mac/temp" -name '*.keychain-db' -o -name '*.p12' -o -name '*.p8' -o -name 'profile*')" ] || fail "$1: a secret is still there"
}
clean() {
  "${runner[@]}" "$here/testflight-send.sh" clean >/dev/null || fail "clean failed"
  [ -z "$(ls -A "$mac/temp")" ] || fail "clean left something"
}

archive
said="$("${runner[@]}" "${signing[@]}" "$here/testflight-send.sh" sign "$lab/archive" 0.1.0 2>&1)" || fail "signing failed: $said"
grep -q '^ok signed: 0.1.0 (20[0-9]*\.[0-9]*)$' <<<"$said" || fail "signing said: $said"
if grep -qE "$team|$owner" <<<"$said"; then fail "signing names the account"; fi
nothing_secret "signing"
same "what of the package only its owner may read" "" "$(zipinfo "$mac/temp/foldbots-testflight/out/FoldBots.ipa" | grep -E '^[-dl]' | grep -vE '^(-rw-r--r--|-rwxr-xr-x|drwxr-xr-x)' || true)"
same "who may enter the folder of the signing" 700 "$(stat -c %a "$mac/temp/foldbots-testflight")"
[ "$(grep '^codesign --force' "$mac/did" | tr '\n' ' ')" = "codesign --force App.framework codesign --force Flutter.framework codesign --force Runner.app " ] || fail "the parts were not signed inside out"
key=(ASC_KEY_ID=KEY1234567 ASC_KEY_P8=made-up ASC_ISSUER_ID=)
"${runner[@]}" "${key[@]}" "$here/testflight-send.sh" send >/dev/null || fail "sending failed"
grep -q -- '--api-key-subject user' "$mac/sent" || fail "the key of one person was not said to be one"
same "the file of the key of one person" ApiKey_KEY1234567.p8 "$(cat "$mac/keys")"
nothing_secret "sending"
"${runner[@]}" "${key[@]}" ASC_ISSUER_ID=01234567-89ab-cdef-0123-456789abcdef "$here/testflight-send.sh" send >/dev/null || fail "sending with a team key failed"
if grep -q -- '--api-key-subject' "$mac/sent"; then fail "a team key was said to be of one person"; fi
same "the file of a team key" AuthKey_KEY1234567.p8 "$(cat "$mac/keys")"
for how in upload quiet; do
  refuses "an upload that failed ($how)" "Apple did not take the build" "${runner[@]}" "${key[@]}" MAC_LOSES="$how" "$here/testflight-send.sh" send
  said="$("${runner[@]}" "${key[@]}" MAC_LOSES="$how" "$here/testflight-send.sh" send 2>&1 || true)"
  if grep -qE "$team|$owner|KEY1234567" <<<"$said"; then fail "a failed upload names the account"; fi
  nothing_secret "an upload that failed"
done
clean

# not_signed <what> <word of the reason> [VARIABLE=value...]
not_signed() {
  local what="$1" word="$2"
  shift 2
  refuses "$what" "$word" "${runner[@]}" "${signing[@]}" "$@" "$here/testflight-send.sh" sign "$lab/archive" 0.1.0
  nothing_secret "$what"
  clean
  archive
}
archive
not_signed "a secret that is missing" "has no IOS_PROFILE" IOS_PROFILE=
not_signed "a certificate that does not open" "did not open" IOS_CERTIFICATE_PASSWORD=wrong
certificate stranger "$subject"
profile strange stranger
not_signed "a profile of another certificate" "not the one of the profile" IOS_PROFILE="$(base64 -w0 "$apple/strange.mobileprovision")"
not_signed "an export that failed" "did not make the package" MAC_LOSES=export
not_signed "entitlements that were lost" "other entitlements" MAC_LOSES=entitlements
"${runner[@]}" GITHUB_ACTIONS=true "${signing[@]}" "$here/testflight-send.sh" sign "$lab/archive" 0.1.0 >"$lab/masked" 2>&1 || fail "signing on GitHub failed"
grep -qx "::add-mask::$team" "$lab/masked" || fail "GitHub is not told to hide the team"
grep -qx "::add-mask::Apple Distribution: $owner ($team)" "$lab/masked" || fail "GitHub is not told to hide the certificate"
clean

### The app itself

archive
app="$lab/archive/Products/Applications/Runner.app"
version="$(sed -n 's/^version: *\([0-9.]*\).*/\1/p' apps/app/pubspec.yaml)"
[[ "$version" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] || fail "the version of the pubspec is not one that Apple takes: $version"
# change <python that changes i>
change() { python3 -I -c 'import plistlib, sys; i = plistlib.load(open(sys.argv[1], "rb")); exec(sys.argv[2]); plistlib.dump(i, open(sys.argv[1], "wb"))' "$app/Info.plist" "$1"; }
check=(python3 -I "$here/testflight-app.py" "$app" 0.1.0)
"${check[@]}" >/dev/null || fail "a good app was refused"
refuses "another version" CFBundleShortVersionString python3 -I "$here/testflight-app.py" "$app" 0.2.0
refuses "another number" CFBundleVersion "${check[@]}" 7
for broken in 'del i["ITSAppUsesNonExemptEncryption"]|ITSAppUsesNonExemptEncryption' 'del i["NSLocalNetworkUsageDescription"]|NSLocalNetworkUsageDescription' \
  'i["UIDeviceFamily"] = [1]|UIDeviceFamily' 'i["DTSDKName"] = "iphoneos18.5"|iOS 26'; do
  archive
  change "${broken%|*}"
  refuses "an app with ${broken%|*}" "${broken#*|}" "${check[@]}"
done
archive
python3 -I "$here/testflight-app.py" "$lab/archive" 0.1.0 >/dev/null || fail "a good archive was refused"
python3 -I -c 'import plistlib, sys; plistlib.dump({}, open(sys.argv[1], "wb"))' "$lab/archive/Info.plist"
refuses "an archive that cannot be exported" ApplicationProperties python3 -I "$here/testflight-app.py" "$lab/archive" 0.1.0
refuses "signing an archive that cannot be exported" ApplicationProperties "${runner[@]}" "${signing[@]}" "$here/testflight-send.sh" sign "$lab/archive" 0.1.0
clean
archive
cp "$app/Info.plist" "$lab/outside.plist"
ln -sf "$lab/outside.plist" "$app/Info.plist"
refuses "an archive whose Info.plist leads elsewhere" "is a link" python3 -I "$here/testflight-app.py" "$lab/archive" 0.1.0
archive
rm "$app/Frameworks/Flutter.framework/PrivacyInfo.xcprivacy"
refuses "an app without Flutter's manifest" "privacy manifest of Flutter" "${check[@]}"

### The owner's script

home="$lab/home"
mkdir -p "$home/Downloads"
cat >"$lab/gh/gh-setup" <<'STAND'
#!/usr/bin/env bash
# Keeps what it is given in files, and every argument.
set -euo pipefail
printf '%s\n' "$*" >>"$GH_LAB/arguments"
case "$1 $2" in
  "secret set") cat >"$GH_LAB/secret-$3" ;;
  "secret list") for file in "$GH_LAB"/secret-*; do echo "${file##*secret-}"; sleep 0.02; done ;;
  "secret delete") rm "$GH_LAB/secret-$3" ;;
  "variable set") echo "$7" >"$GH_LAB/variable" ;;
  api\ repos/x/y) echo "${GH_ADMIN-true}" ;;
  "api -X") cat >/dev/null; [ "$3" != POST ] || echo "branch main" >"$GH_LAB/policies" ;;
  api\ */deployment-branch-policies) cat "$GH_LAB/policies" ;;
  *) echo "not known: $*" >&2; exit 1 ;;
esac
STAND
mkdir "$lab/setup"
mv "$lab/gh/gh-setup" "$lab/setup/gh"
chmod +x "$lab/setup/gh"
: >"$lab/setup/policies"
owner_runs=(env HOME="$home" GH_LAB="$lab/setup" PATH="$lab/setup:$PATH" FOLDBOTS_REPOSITORY=x/y "$here/testflight-setup.sh")
"${owner_runs[@]}" begin >/dev/null || fail "begin failed"
request="$home/.config/foldbots/testflight/FoldBots.certSigningRequest"
cmp -s "$request" "$home/Downloads/FoldBots.certSigningRequest" || fail "the request is not where a person finds it"
same "what of ours is in Downloads" FoldBots.certSigningRequest "$(ls "$home/Downloads")"
same "who reads the key" 600 "$(stat -c %a "$home/.config/foldbots/testflight/key.pem")"
sum="$(sha256sum "$request")"
"${owner_runs[@]}" begin >/dev/null
same "the request of a second time" "$sum" "$(sha256sum "$request")"
certificate own "$subject" "$request"
profile own own
given="$lab/given"
mkdir "$given"
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$given/ApiKey_KEY1234567.p8" 2>/dev/null
refuses "a folder without the certificate" "no certificate" "${owner_runs[@]}" finish "$given"
cp "$apple/ours.cer" "$given/distribution.cer"
cp "$apple/own.mobileprovision" "$given/"
refuses "a certificate of another request" "of another request" "${owner_runs[@]}" finish "$given"
cp "$apple/own.cer" "$given/distribution.cer"
cp "$apple/good.mobileprovision" "$given/own.mobileprovision"
refuses "a profile of another certificate" "of another certificate" "${owner_runs[@]}" finish "$given"
cp "$apple/own.mobileprovision" "$given/own.mobileprovision"
cp "$apple/own.mobileprovision" "$given/second.mobileprovision"
refuses "two profiles" "more than one" "${owner_runs[@]}" finish "$given"
rm "$given/second.mobileprovision"
refuses "somebody else's repository" "as an owner" env GH_ADMIN=false "${owner_runs[@]}" finish "$given"
echo "branch other" >"$lab/setup/policies"
refuses "an environment that is open to others" "more than main" "${owner_runs[@]}" finish "$given"
given_to_github() { (cd "$lab/setup" && find . -name 'secret-*' -o -name variable) | sed 's|^./||' | sort | tr '\n' ' '; }
[ -z "$(given_to_github)" ] || fail "something was given to GitHub before all was right"
: >"$lab/setup/policies"
echo old >"$lab/setup/secret-ASC_ISSUER_ID"
said="$("${owner_runs[@]}" finish "$given" 2>&1 </dev/null)" || fail "finish failed: $said"
same "what GitHub has" "secret-ASC_KEY_ID secret-ASC_KEY_P8 secret-IOS_CERTIFICATE_P12 secret-IOS_CERTIFICATE_PASSWORD secret-IOS_PROFILE variable " "$(given_to_github)"
same "the variable" on "$(cat "$lab/setup/variable")"
cmp -s "$lab/setup/secret-ASC_KEY_P8" "$given/ApiKey_KEY1234567.p8" || fail "the key is another"
base64 -d "$lab/setup/secret-IOS_CERTIFICATE_P12" >"$lab/back.p12"
openssl pkcs12 -in "$lab/back.p12" -nodes -passin "file:$lab/setup/secret-IOS_CERTIFICATE_PASSWORD" 2>/dev/null |
  openssl x509 -outform DER | cmp -s - "$apple/own.cer" || fail "the certificate does not open with its password"
for word in "$(cat "$lab/setup/secret-IOS_CERTIFICATE_PASSWORD")" KEY1234567 "$team" "$owner" "$(sed -n 2p "$given/ApiKey_KEY1234567.p8")"; do
  if grep -qF -- "$word" <<<"$said"; then fail "the script shows a secret"; fi
  if grep -qF -- "$word" "$lab/setup/arguments"; then fail "a secret was an argument"; fi
done
[ -z "$(ls -A "$home/.config/foldbots/testflight")" ] || fail "the key of the certificate is still on the computer"
# What GitHub has is what the signing takes.
archive
said="$("${runner[@]}" IOS_CERTIFICATE_P12="$(cat "$lab/setup/secret-IOS_CERTIFICATE_P12")" IOS_CERTIFICATE_PASSWORD="$(cat "$lab/setup/secret-IOS_CERTIFICATE_PASSWORD")" \
  IOS_PROFILE="$(cat "$lab/setup/secret-IOS_PROFILE")" "$here/testflight-send.sh" sign "$lab/archive" 0.1.0 2>&1)" || fail "what the setup gave does not sign: $said"
clean

# A certificate that was there already, and a team key: both ask, and show nothing. A terminal is not needed.
rm "$given/distribution.cer" "$given/ApiKey_KEY1234567.p8"
cp "$apple/ours.p12" "$given/theirs.p12"
cp "$apple/good.mobileprovision" "$given/own.mobileprovision"
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$given/AuthKey_KEY1234567.p8" 2>/dev/null
refuses "a wrong password" "does not open with this password" sh -c 'echo wrong | "$@"' x "${owner_runs[@]}" finish "$given"
printf 'made-up\n01234567-89ab-cdef-0123-456789abcdef\n' | "${owner_runs[@]}" finish "$given" >"$lab/said" 2>&1 || fail "a .p12 and a team key were refused: $(cat "$lab/said")"
if grep -qE '01234567-|made-up$' "$lab/said"; then fail "what was typed is shown"; fi
same "the issuer" 01234567-89ab-cdef-0123-456789abcdef "$(cat "$lab/setup/secret-ASC_ISSUER_ID")"

### The workflows

python3 -I - <<'PY' || failed=1
import pathlib, re, sys
wrong = []
flows = {path.name: path.read_text() for path in pathlib.Path(".github/workflows").glob("*.yml")}
for name, text in flows.items():
    if name != "testflight.yml" and re.search(r"secrets\.|environment:", text):
        wrong.append(f"{name} names a secret or an environment, and only testflight.yml may")
    for used in re.findall(r"uses: (\S+)", text):
        if not used.startswith("./") and not re.search(r"@[0-9a-f]{40}$", used):
            wrong.append(f"{name}: {used} is not pinned by commit")
    if "pull_request_target" in text:
        wrong.append(f"{name} runs for a fork with this repository's rights")
flow = flows["testflight.yml"]
before, send = flow.split("\n  send:\n")
if "secrets." in before or "environment:" in before or "pull_request" in flow or "secrets: inherit" in flow:
    wrong.append("testflight.yml gives a secret to more than the job send")
# Its one text of its own is the proof, whose cases are above.
if sorted(re.findall(r"run: (?!tar )(\S+)", send)) != ["scripts/testflight-due.sh"] + ["scripts/testflight-send.sh"] * 3 + ["|"]:
    wrong.append("the job send runs something else than its scripts")
for job in before, send:
    if not 0 <= job.find("- name: The commit is of main") < job.index("run: scripts/"):
        wrong.append("a script of the commit runs before it is proven to be of main")
if "if: always() && steps.main.outcome == 'success'" not in send:
    wrong.append("the cleaning runs a script of a commit that may not be of main")
if len(re.findall(r"group: \$\{\{ github.event_name == 'workflow_dispatch' && !inputs.send && 'testflight-try-\w+' \|\| 'testflight-\w+' \}\}", flow)) != 2:
    wrong.append("a try by hand that sends nothing shares a queue with what is sent")
if "- name: Send to TestFlight\n" not in send or "run-name: TestFlight ${{" not in flow:
    wrong.append("scripts/testflight-due.sh finds a run by its name and by its step, and one of them has another name now")
sys.exit("\n".join("FAIL " + one for one in wrong) or 0)
PY

[ "$failed" = 0 ] && echo "testflight: every case holds"
exit "$failed"

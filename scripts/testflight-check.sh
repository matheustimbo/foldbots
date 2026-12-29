#!/usr/bin/env bash
# The cases of scripts/testflight-*.sh and .py, on Linux, with stand-ins for GitHub and for Apple's tools. What only a Mac
# and Apple can say, it does not say: docs/testflight.md has the list. No secret, no network, one minute at most.
set -euo pipefail
cd "$(dirname "$0")/.."
here="$PWD/scripts"
lab="$(mktemp -d)"
trap 'rm -rf "${lab:?}"' EXIT
# Three parts that need nothing of each other run at the same time, so a failure is a file.
failure="$lab/failed"
fail() { echo "FAIL $1" >&2; : >"$failure"; }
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

(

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
# ran <id> <event> <commit> <how the step of sending ended> [<the step>]
ran() {
  runs="$(jq -c --argjson id "$1" --arg event "$2" --arg title "TestFlight $3" '[{id: $id, event: $event, display_title: $title}] + .' <<<"$runs")"
  jq -n --argjson runs "$runs" '{workflow_runs: $runs}' >"$lab/gh/runs"
  jq -n --arg how "$4" --arg step "${5:-Send to TestFlight}" '{jobs: [{steps: null}, {steps: [{name: "Sign", conclusion: "success"}, {name: $step, conclusion: $how}]}]}' >"$lab/gh/jobs-$1"
}
# due <what> <want> <commit> [VARIABLE=value...]: of the app $for
for=ios
due() {
  local what="$1" want="$2" at="$3" got
  shift 3
  got="$(cd "$lab/clone" && env GH_LAB="$lab/gh" PATH="$lab/gh:$PATH" GITHUB_REPOSITORY=x/y GITHUB_RUN_ATTEMPT=1 "$@" scripts/testflight-due.sh "$for" "$at" 2>/dev/null)" || got=error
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
# The Mac app has an answer of its own, in the same runs.
cp "$lab/gh/jobs-6" "$lab/gh/jobs-5"
for=mac
due "the first build of the Mac app" due=true "$first"
ran 7 workflow_dispatch "$newest" success "Send the Mac app to TestFlight"
due "the Mac app again" due=false "$newest"
only_mac="$(commit apps/app/macos/Runner/a.swift)"
due "a change of the Mac app alone" due=true "$only_mac"
due "an older Mac app, before its build" due=false "$newest" NEWEST_ONLY=true BY_HAND=true
for=ios
due "a change of the Mac app alone, for iOS" due=false "$only_mac"
due "the iOS app, as main has a newer Mac app" due=true "$newest" NEWEST_ONLY=true BY_HAND=true
only_ios="$(commit apps/app/ios/Runner/a.swift)"
due "a change of the iOS app alone" due=true "$only_ios"
ran 8 workflow_run "$only_ios" success
for=mac
due "a Mac app that did not go, where the iOS app did" due=true "$only_ios"
ran 9 workflow_run "$only_ios" failure "Send the Mac app to TestFlight"
due "a Mac app whose sending failed" due=true "$only_ios"
for=tv
due "an app that is neither" error "$only_ios"
for=ios
stray="$(cd "$lab/clone" && git checkout -q -b stray && echo x >stray && git add -A && git commit -qm x && git rev-parse HEAD && git checkout -q main)"
due "a commit that is not of main" error "$stray" BY_HAND=true

# The step of the workflow that comes before any script of the commit, as it is written there.
python3 -I - "$lab/proof.sh" <<'PY' || : >"$failure"
import pathlib, re, sys, textwrap
flow = pathlib.Path(".github/workflows/testflight.yml").read_text()
steps = re.findall(r"(?:      - |        )name: The commit is of main\n(?:        .*\n)*?        run: \|\n((?:          .*\n)+)", flow)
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

) &
parts=("$!")

### What Apple gives, made up here

team=AB12CD34EF
owner="Made Up Firm"
apple="$lab/apple"
mkdir "$apple"
# certificate <name> <subject> [<request>]: a certificate, of the key of the request or of its own.
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$apple/ca.key" -out "$apple/ca.pem" -subj "/CN=Made Up CA" -days 30 2>/dev/null
certificate() {
  [ -n "${3-}" ] || openssl req -new -newkey rsa:2048 -nodes -keyout "$apple/$1.key" -out "$apple/$1.csr" -subj "/CN=x" 2>/dev/null
  openssl x509 -req -in "${3:-$apple/$1.csr}" -CA "$apple/ca.pem" -CAkey "$apple/ca.key" -CAcreateserial -days 30 -subj "$2" -outform DER -out "$apple/$1.cer" 2>/dev/null
}
# profile <name> <certificate> [<python that changes p>] [<extension>]
profile() {
  python3 -I - "$apple/$2.cer" "$team" "$owner" "${3-}" >"$apple/$1.plist" <<'PY'
import datetime, plistlib, sys
cer, team, owner, change = sys.argv[1:]
p = {"Name": "FoldBots store", "UUID": "01234567-89ab-cdef-0123-456789abcdef", "TeamName": owner, "TeamIdentifier": [team],
     "Platform": ["iOS", "xrOS", "visionOS"], "ExpirationDate": datetime.datetime.now() + datetime.timedelta(days=300), "DeveloperCertificates": [open(cer, "rb").read()],
     "Entitlements": {"application-identifier": team + ".dev.foldbots.app", "com.apple.developer.team-identifier": team,
                      "beta-reports-active": True, "get-task-allow": False, "keychain-access-groups": [team + ".*", "com.apple.token"]}}
exec(change)
sys.stdout.buffer.write(plistlib.dumps(p))
PY
  openssl smime -sign -nodetach -binary -in "$apple/$1.plist" -signer "$apple/ca.pem" -inkey "$apple/ca.key" -outform DER -out "$apple/$1.${4:-mobileprovision}" 2>/dev/null
}
# What makes it one of a Mac.
of_a_mac='p["Platform"] = ["OSX"]; p["Entitlements"] = {"com.apple.application-identifier": team + ".dev.foldbots.app", "com.apple.developer.team-identifier": team, "keychain-access-groups": [team + ".*"]}'
mac_profile() { profile "$1" "$2" "$of_a_mac; ${3-}" provisionprofile; }
subject="/CN=Apple Distribution: $owner ($team)/OU=$team/O=$owner"

### The profile

certificate ours "$subject"
profile good ours
mkdir "$lab/profile"
said="$(python3 -I "$here/testflight-profile.py" ios "$lab/profile" <"$apple/good.plist" 2>&1)" || fail "a good profile was refused: $said"
same "what a good profile says" "" "$said"
same "the entitlements" "application-identifier beta-reports-active com.apple.developer.team-identifier get-task-allow" \
  "$(python3 -I -c 'import plistlib, sys; print(*sorted(plistlib.load(open(sys.argv[1], "rb"))))' "$lab/profile/entitlements.plist")"
same "whether Xcode may ask for another number" False \
  "$(python3 -I -c 'import plistlib, sys; print(plistlib.load(open(sys.argv[1], "rb"))["manageAppVersionAndBuildNumber"])' "$lab/profile/options.plist")"
bad() {
  profile bad ours "$3"
  # shellcheck disable=SC2016 # the inner shell expands them
  refuses "a profile $1" "$2" sh -c 'exec python3 -I "$1" ios <"$2"' x "$here/testflight-profile.py" "$apple/bad.plist"
}
bad "of another app" "of another app" 'p["Entitlements"]["application-identifier"] = team + ".com.example.other"'
bad "of every app" "of another app" 'p["Entitlements"]["application-identifier"] = team + ".*"'
bad "for some devices" "of the kind App Store Connect" 'p["ProvisionedDevices"] = ["x"]'
bad "for development" "of the kind App Store Connect" 'p["Entitlements"]["get-task-allow"] = True'
bad "that expired" "has expired" 'p["ExpirationDate"] = datetime.datetime(2020, 1, 1)'
bad "without TestFlight" "not for TestFlight" 'del p["Entitlements"]["beta-reports-active"]'
bad "of a Mac" "not one of an app for iOS" "$of_a_mac"

# The Mac's: another name for the same thing, the sandbox of Release.entitlements, and no word of TestFlight.
certificate app_mac "/CN=3rd Party Mac Developer Application: $owner ($team)/OU=$team/O=$owner"
mac_profile good_mac app_mac
mkdir "$lab/profile-mac"
said="$(python3 -I "$here/testflight-profile.py" mac "$lab/profile-mac" <"$apple/good_mac.plist" 2>&1)" || fail "a good profile of a Mac was refused: $said"
same "what a good profile of a Mac says" "" "$said"
same "the entitlements of the Mac app" "com.apple.application-identifier=$team.dev.foldbots.app com.apple.developer.team-identifier=$team com.apple.security.app-sandbox=True com.apple.security.files.user-selected.read-only=True com.apple.security.network.client=True" \
  "$(python3 -I -c 'import plistlib, sys; print(*sorted(f"{a}={b}" for a, b in plistlib.load(open(sys.argv[1], "rb")).items()))' "$lab/profile-mac/entitlements.plist")"
bad_mac() {
  mac_profile bad app_mac "$3"
  # shellcheck disable=SC2016 # the inner shell expands them
  refuses "a profile of a Mac $1" "$2" sh -c 'exec python3 -I "$1" mac <"$2"' x "$here/testflight-profile.py" "$apple/bad.plist"
}
bad_mac "that is one of iOS" "not one of an app for the Mac" 'p["Platform"] = ["iOS"]'
bad_mac "without the identifier" "not one of an app for the Mac" 'del p["Entitlements"]["com.apple.application-identifier"]'
bad_mac "of every app" "of another app" 'p["Entitlements"]["com.apple.application-identifier"] = team + ".*"'
bad_mac "for direct distribution" "of the kind App Store Connect" 'p["ProvisionsAllDevices"] = True'
bad_mac "for some Macs" "of the kind App Store Connect" 'p["ProvisionedDevices"] = ["x"]'
bad_mac "that expired" "has expired" 'p["ExpirationDate"] = datetime.datetime(2020, 1, 1)'

### What a log may show

cat >"$lab/said" <<SAID
Uploading 3 files
ERROR: "$owner" ($team) has no access, says someone@example.com, key 9Z8Y7X6W5V
error: No signing certificate "iOS Distribution" found for "Apple Distribution: Other Name (ZZ99ZZ99ZZ)"
error: productbuild: Could not find "3rd Party Mac Developer Installer: Third Name (YY88YY88YY)"
Error ITMS-90062: the value 20261228.905 for CFBundleVersion must be higher; delivery 01234567-89AB-cdef-0123-456789abcdef
SAID
shown="$(python3 -I "$here/testflight-hide.py" "$lab/said" "$lab/profile/hidden")"
for word in "$owner" "$team" someone@ 9Z8Y7X6W5V "Other Name" ZZ99ZZ99ZZ "Third Name" YY88YY88YY 01234567 "3 files"; do
  if grep -qiF -- "$word" <<<"$shown"; then fail "the log shows $word"; fi
done
for word in "has no access" ITMS-90062 20261228.905; do grep -qF -- "$word" <<<"$shown" || fail "the log does not say $word"; done

# A name with accents, in each way that a tool may write it. The words around it have to stay, where the line can be read.
python3 -I - "$here/testflight-hide.py" "$lab" <<'PY' || : >"$failure"
import html, pathlib, subprocess, sys, unicodedata, urllib.parse
script, lab = sys.argv[1], pathlib.Path(sys.argv[2])
name = "Comércio São João"
(lab / "accents").write_bytes((name + "\n").encode())
def each(change):
    return "".join(change(one) if ord(one) > 127 else one for one in name).encode()
def octets(form):
    return each(lambda one: "".join(form % byte for byte in one.encode()))
readable = {
    "as it is": name.encode(),
    "an accent apart": unicodedata.normalize("NFD", name).encode(),
    "in capitals": name.upper().encode(),
    "a dictionary of macOS": each(lambda one: "\\U%04x" % ord(one)),
    "the same with an accent apart": "".join(one if ord(one) < 128 else "\\U%04x" % ord(one) for one in unicodedata.normalize("NFD", name)).encode(),
    "eight digits": each(lambda one: "\\U%08x" % ord(one)),
    "JSON": each(lambda one: "\\u%04X" % ord(one)),
    "JSON in JSON": each(lambda one: "\\\\u%04x" % ord(one)),
    "Swift": each(lambda one: "\\u{%x}" % ord(one)),
    "XML": each(lambda one: "&#%d;" % ord(one)),
    "XML in hex": each(lambda one: "&#x%x;" % ord(one)),
    "XML in XML": each(lambda one: "&amp;#%d;" % ord(one)),
    "HTML": each(lambda one: "&%s;" % html.entities.codepoint2name[ord(one)]),
    "a URL": urllib.parse.quote(name).encode(),
    "a form": urllib.parse.quote_plus(name).encode(),
    "a URL in a URL": urllib.parse.quote(urllib.parse.quote(name)).encode(),
    "octal": octets("\\%03o"),
    "hex": octets("\\x%02x"),
    "question marks": each(lambda one: "?"),
    "a sign for what was lost": each(lambda one: "\ufffd"),
}
unreadable = {
    "Latin-1": name.encode("latin-1"),
    "the old letters of a Mac": name.encode("mac_roman"),
    "octal of Latin-1": each(lambda one: "\\%03o" % ord(one)),
    "a URL of Latin-1": urllib.parse.quote(name, encoding="latin-1").encode(),
    "the signs of vis": each(lambda one: "".join("\\M-%c" % (byte & 0x7F) for byte in one.encode())),
    "half a letter": name.encode() + b" \\ud83d",
}
wrong = []
for how, said in [*readable.items(), *unreadable.items()]:
    (lab / "accented").write_bytes(b"error first: all is well\nerror one: provider " + said + b" may not\nerror last: all is well\n")
    shown = subprocess.run([sys.executable, "-I", script, lab / "accented", lab / "accents"], capture_output=True).stdout.decode()
    if any(part in shown.lower() for part in ("com\u00e9", "rcio", "jo\u00e3o", " s", "jo")):
        wrong.append(f"the log shows a name with accents, written as {how}: {shown!r}")
    if "error first: all is well" not in shown or "error last: all is well" not in shown:
        wrong.append(f"the lines beside a name written as {how} are gone: {shown!r}")
    if how in readable and "error one: provider [hidden] may not" not in shown:
        wrong.append(f"the error is gone with a name written as {how}: {shown!r}")
    if how in unreadable and "left out" not in shown:
        wrong.append(f"the log does not say that it left out a line, with a name written as {how}: {shown!r}")
# A line break that was written out stays in its line: nothing that a tool says gives an order to GitHub.
(lab / "accented").write_bytes(b"error%0A::stop-commands::x\\u000a::stop-commands::y &#10;::stop-commands::z\n")
shown = subprocess.run([sys.executable, "-I", script, lab / "accented", lab / "accents"], capture_output=True).stdout.decode()
if "\n::" in shown:
    wrong.append(f"a line break came out of a log: {shown!r}")
sys.exit("\n".join("FAIL " + one for one in wrong) or 0)
PY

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
    rm -f "$MAC_LAB"/imported-*
    openssl pkcs12 -in "$2" -nokeys -passin "pass:$8" -out "$MAC_LAB/all.pem" 2>/dev/null
    awk -v to="$MAC_LAB/imported-" '/BEGIN/ {n++} n {print >(to n)}' "$MAC_LAB/all.pem" ;;
  find-identity)
    for one in "$MAC_LAB"/imported-*; do
      name="$(openssl x509 -in "$one" -noout -subject -nameopt multiline | sed -n 's/^ *commonName *= //p')"
      # One that signs packages is not among those that sign code.
      if [[ "$*" == *"-p codesigning"* && "$name" == *Installer* ]]; then continue; fi
      printf '  1) %s "%s"\n' "$(openssl x509 -in "$one" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')" "$name"
    done ;;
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
[ "${MAC_LOSES-}" != export ] || { echo 'error: exportArchive No profiles for team AB12CD34EF of Made Up Firm'; exit 70; }
[ -f "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/foldbots-testflight.mobileprovision" ]
mkdir -p "$5/Payload" && cp -R "$3/Products/Applications/Runner.app" "$5/Payload/"
(cd "$5" && zip -qr app.ipa Payload && rm -r Payload)
STAND
cat >"$mac/bin/xattr" <<'STAND'
#!/usr/bin/env bash
echo "xattr $1 $(basename "$2")" >>"$MAC_LAB/did"
STAND
cat >"$mac/bin/productbuild" <<'STAND'
#!/usr/bin/env bash
# The package is a tar. productsign puts the name of who signed it beside the app.
set -euo pipefail
echo "productbuild" >>"$MAC_LAB/did"
[ "${MAC_LOSES-}" != export ] || { echo 'productbuild: error: Could not find "3rd Party Mac Developer Installer: Made Up Firm (AB12CD34EF)"'; exit 1; }
[ "$1 $3" = "--component /Applications" ] || { echo "not as its manual says: $*"; exit 1; }
box="$(mktemp -d)"
mkdir -p "$box/dev.foldbots.app.pkg/Payload"
cp -R "$2" "$box/dev.foldbots.app.pkg/Payload/"
[ "${MAC_LOSES-}" != profile ] || rm "$box/dev.foldbots.app.pkg/Payload/FoldBots.app/Contents/embedded.provisionprofile"
tar -cf "$4" -C "$box" .
rm -r "$box"
STAND
cat >"$mac/bin/productsign" <<'STAND'
#!/usr/bin/env bash
set -euo pipefail
echo "productsign" >>"$MAC_LAB/did"
[[ "$1 $3 $5" = "--sign --keychain --timestamp=none" && "$2" =~ ^[0-9A-F]{40}$ ]] || { echo "not as its manual says: $*"; exit 1; }
box="$(mktemp -d)"
security find-identity -v "$4" | sed -n "s/.*$2 //p" >"$box/signed-by"
cp "$6" "$7"
[ "${MAC_LOSES-}" = signature ] || tar -rf "$7" -C "$box" ./signed-by
rm -r "$box"
STAND
cat >"$mac/bin/pkgutil" <<'STAND'
#!/usr/bin/env bash
set -euo pipefail
case "$1" in
  --check-signature) tar -xOf "$2" ./signed-by || { echo "Status: no signature"; exit 1; } ;;
  --expand-full) mkdir "$3"; tar -xf "$2" -C "$3" ;;
esac
STAND
cat >"$mac/bin/xcrun" <<'STAND'
#!/usr/bin/env bash
set -euo pipefail
printf '%s\n' "$*" >"$MAC_LAB/sent"
ls "$API_PRIVATE_KEYS_DIR" >"$MAC_LAB/keys"
case "${MAC_LOSES-}" in
  upload) echo "ERROR: Made Up Firm AB12CD34EF cannot do this ITMS-90000"; exit 1 ;;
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
# mac_app: the same for the Mac, with a program of two processors for each that is one.
mac_app() {
  rm -rf "${lab:?}/FoldBots.app"
  local app="$lab/FoldBots.app/Contents" part
  mkdir -p "$app/MacOS" "$app/Resources"
  touch "$app/Resources/Assets.car" "$app/Resources/AppIcon.icns"
  for part in App FlutterMacOS; do
    mkdir -p "$app/Frameworks/$part.framework/Versions/A/Resources"
    ln -s A "$app/Frameworks/$part.framework/Versions/Current"
    ln -s Versions/Current/Resources "$app/Frameworks/$part.framework/Resources"
    ln -s "Versions/Current/$part" "$app/Frameworks/$part.framework/$part"
    program "$app/Frameworks/$part.framework/Versions/A/$part" 6 0x01000007 0x0100000C
  done
  touch "$app/Frameworks/FlutterMacOS.framework/Versions/A/Resources/PrivacyInfo.xcprivacy"
  program "$app/MacOS/FoldBots" 2 0x01000007 0x0100000C
  python3 -I - apps/app/macos/Runner/Info.plist "$app/Info.plist" <<'PY'
import plistlib, sys
info = plistlib.load(open(sys.argv[1], "rb"))
# What Xcode fills in.
info.update(CFBundleIdentifier="dev.foldbots.app", CFBundleShortVersionString="0.1.0", CFBundleVersion="1", CFBundleExecutable="FoldBots",
            CFBundleIconFile="AppIcon", CFBundleSupportedPlatforms=["MacOSX"], LSMinimumSystemVersion="12.0", DTSDKName="macosx26.5")
plistlib.dump(info, open(sys.argv[2], "wb"))
PY
  chmod -R u=rwX,go=rX "$lab/FoldBots.app"
}
# program <file> <type: 2 a program, 6 a library> <processor...>, and with FAT=64 in a file of the newer kind for several
program() {
  python3 -I - "$@" <<'PY'
import os, struct, sys
path, sort, *processors = sys.argv[1:]
parts = [struct.pack("<8I", 0xFEEDFACF, int(one, 16), 0, int(sort), 0, 0, 0, 0) for one in processors]
newer = os.environ.get("FAT") == "64"
head = struct.pack(">2I", 0xCAFEBABF if newer else 0xCAFEBABE, len(parts))
for n, one in enumerate(processors):
    head += struct.pack(">2I2Q2I" if newer else ">5I", int(one, 16), 0, 4096 + 32 * n, 32, 0, *[0] * newer)
open(path, "wb").write(parts[0] if len(parts) == 1 else head.ljust(4096, b"\0") + b"".join(parts))
PY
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
said="$("${runner[@]}" "${signing[@]}" "$here/testflight-send.sh" sign ios "$lab/archive" 0.1.0 2>&1)" || fail "signing failed: $said"
grep -q '^ok signed: ios 0.1.0 (20[0-9]*\.[0-9]*)$' <<<"$said" || fail "signing said: $said"
if grep -qE "$team|$owner" <<<"$said"; then fail "signing names the account"; fi
nothing_secret "signing"
same "what of the package only its owner may read" "" "$(zipinfo "$mac/temp/foldbots-testflight/out/FoldBots.ipa" | grep -E '^[-dl]' | grep -vE '^(-rw-r--r--|-rwxr-xr-x|drwxr-xr-x)' || true)"
same "who may enter the folder of the signing" 700 "$(stat -c %a "$mac/temp/foldbots-testflight")"
[ "$(grep '^codesign --force' "$mac/did" | tr '\n' ' ')" = "codesign --force App.framework codesign --force Flutter.framework codesign --force Runner.app " ] || fail "the parts were not signed inside out"
key=(ASC_KEY_ID=KEY1234567 ASC_KEY_P8=made-up ASC_ISSUER_ID=)
"${runner[@]}" "${key[@]}" "$here/testflight-send.sh" send ios >/dev/null || fail "sending failed"
grep -q -- '/FoldBots.ipa --platform ios ' "$mac/sent" || fail "the iOS app was not sent as one"
grep -q -- '--api-key-subject user' "$mac/sent" || fail "the key of one person was not said to be one"
same "the file of the key of one person" ApiKey_KEY1234567.p8 "$(cat "$mac/keys")"
nothing_secret "sending"
"${runner[@]}" "${key[@]}" ASC_ISSUER_ID=01234567-89ab-cdef-0123-456789abcdef "$here/testflight-send.sh" send ios >/dev/null || fail "sending with a team key failed"
if grep -q -- '--api-key-subject' "$mac/sent"; then fail "a team key was said to be of one person"; fi
same "the file of a team key" AuthKey_KEY1234567.p8 "$(cat "$mac/keys")"
for how in upload quiet; do
  refuses "an upload that failed ($how)" "Apple did not take the build" "${runner[@]}" "${key[@]}" MAC_LOSES="$how" "$here/testflight-send.sh" send ios
  said="$("${runner[@]}" "${key[@]}" MAC_LOSES="$how" "$here/testflight-send.sh" send ios 2>&1 || true)"
  if grep -qE "$team|$owner|KEY1234567" <<<"$said"; then fail "a failed upload names the account"; fi
  nothing_secret "an upload that failed"
done
clean

# not_signed <what> <word of the reason> [VARIABLE=value...]
not_signed() {
  local what="$1" word="$2"
  shift 2
  refuses "$what" "$word" "${runner[@]}" "${signing[@]}" "$@" "$here/testflight-send.sh" sign ios "$lab/archive" 0.1.0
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
"${runner[@]}" GITHUB_ACTIONS=true "${signing[@]}" "$here/testflight-send.sh" sign ios "$lab/archive" 0.1.0 >"$lab/masked" 2>&1 || fail "signing on GitHub failed"
grep -qx "::add-mask::$team" "$lab/masked" || fail "GitHub is not told to hide the team"
grep -qx "::add-mask::Apple Distribution: $owner ($team)" "$lab/masked" || fail "GitHub is not told to hide the certificate"
clean

archive
python3 -I -c 'import plistlib, sys; plistlib.dump({}, open(sys.argv[1], "wb"))' "$lab/archive/Info.plist"
refuses "signing an archive that cannot be exported" ApplicationProperties "${runner[@]}" "${signing[@]}" "$here/testflight-send.sh" sign ios "$lab/archive" 0.1.0
clean

### The same for the Mac app

openssl req -new -key "$apple/app_mac.key" -out "$apple/app_mac.csr" -subj "/CN=x" 2>/dev/null
certificate installer_mac "/CN=3rd Party Mac Developer Installer: $owner ($team)/OU=$team/O=$owner" "$apple/app_mac.csr"
# pack <file> <certificate...>: of one key, as the owner's script packs them.
pack() {
  local to="$1" one
  shift
  for one in "$@"; do openssl x509 -inform DER -in "$apple/$one.cer"; done >"$apple/pack.pem"
  openssl pkcs12 -export -inkey "$apple/app_mac.key" -in "$apple/pack.pem" -passout pass:made-up -out "$to"
}
pack "$apple/mac.p12" app_mac installer_mac
signing_mac=(MAC_CERTIFICATE_P12="$(base64 -w0 "$apple/mac.p12")" MAC_CERTIFICATE_PASSWORD=made-up MAC_PROFILE="$(base64 -w0 "$apple/good_mac.provisionprofile")")
mac_app
: >"$mac/did"
said="$("${runner[@]}" "${signing_mac[@]}" "$here/testflight-send.sh" sign mac "$lab/FoldBots.app" 0.1.0 2>&1)" || fail "signing the Mac app failed: $said"
grep -q '^ok signed: mac 0.1.0 (20[0-9]*\.[0-9]*)$' <<<"$said" || fail "signing the Mac app said: $said"
if grep -qE "$team|$owner" <<<"$said"; then fail "signing the Mac app names the account"; fi
nothing_secret "signing the Mac app"
same "the order of the signing of the Mac app" \
  "xattr -cr FoldBots.app codesign --force App.framework codesign --force FlutterMacOS.framework codesign --force FoldBots.app productbuild productsign codesign --verify FoldBots.app codesign -d FoldBots.app " \
  "$(grep -v '^security' "$mac/did" | tr '\n' ' ')"
same "who may read the package of the Mac app" "" "$(tar -tvf "$mac/temp/foldbots-testflight/out/FoldBots.pkg" ./dev.foldbots.app.pkg/Payload/FoldBots.app | grep -vE '^(-rw-r--r--|-rwxr-xr-x|drwxr-xr-x|l)' || true)"
"${runner[@]}" "${key[@]}" "$here/testflight-send.sh" send mac >/dev/null || fail "sending the Mac app failed"
grep -q -- '/FoldBots.pkg --platform macos ' "$mac/sent" || fail "the Mac app was not sent as one"
refuses "sending the app that was not signed" "nothing was signed" "${runner[@]}" "${key[@]}" "$here/testflight-send.sh" send ios
clean
# not_signed_mac <what> <word of the reason> [VARIABLE=value...]
not_signed_mac() {
  local what="$1" word="$2"
  shift 2
  mac_app
  refuses "$what" "$word" "${runner[@]}" "${signing_mac[@]}" "$@" "$here/testflight-send.sh" sign mac "$lab/FoldBots.app" 0.1.0
  nothing_secret "$what"
  clean
}
not_signed_mac "a secret of the Mac that is missing" "has no MAC_PROFILE" MAC_PROFILE=
not_signed_mac "a Mac app with the profile of iOS" "not one of an app for the Mac" MAC_PROFILE="$(base64 -w0 "$apple/good.mobileprovision")"
pack "$apple/half.p12" app_mac
not_signed_mac "a Mac app with no certificate for its installer" "certificate of the installer is missing" MAC_CERTIFICATE_P12="$(base64 -w0 "$apple/half.p12")"
pack "$apple/half.p12" installer_mac
not_signed_mac "a Mac app with the installer's certificate alone" "not the one of the profile" MAC_CERTIFICATE_P12="$(base64 -w0 "$apple/half.p12")"
not_signed_mac "a package that was not made" "the package was not made" MAC_LOSES=export
not_signed_mac "a package that nobody signed" "the package is not signed" MAC_LOSES=signature
not_signed_mac "a package without the profile" "no app with a profile" MAC_LOSES=profile
not_signed_mac "a Mac app that lost its entitlements" "other entitlements" MAC_LOSES=entitlements
mac_app
"${runner[@]}" GITHUB_ACTIONS=true "${signing_mac[@]}" "$here/testflight-send.sh" sign mac "$lab/FoldBots.app" 0.1.0 >"$lab/masked" 2>&1 || fail "signing the Mac app on GitHub failed: $(cat "$lab/masked")"
grep -qxE "::add-mask::[0-9A-F]{40}" "$lab/masked" || fail "GitHub is not told to hide the SHA-1 of a certificate"
grep -qx "::add-mask::3rd Party Mac Developer Installer: $owner ($team)" "$lab/masked" || fail "GitHub is not told to hide the certificate of the installer"
clean

### The app itself

apps() {
  local lab="$lab/apps" # where archive and mac_app make theirs
  mkdir "$lab"

archive
app="$lab/archive/Products/Applications/Runner.app"
version="$(sed -n 's/^version: *\([0-9.]*\).*/\1/p' apps/app/pubspec.yaml)"
[[ "$version" =~ ^[0-9]+(\.[0-9]+){0,2}$ ]] || fail "the version of the pubspec is not one that Apple takes: $version"
# change <python that changes i>
change() { python3 -I -c 'import plistlib, sys; i = plistlib.load(open(sys.argv[1], "rb")); exec(sys.argv[2]); plistlib.dump(i, open(sys.argv[1], "wb"))' "$app/Info.plist" "$1"; }
check=(python3 -I "$here/testflight-app.py" ios "$app" 0.1.0)
"${check[@]}" >/dev/null || fail "a good app was refused"
refuses "another version" CFBundleShortVersionString python3 -I "$here/testflight-app.py" ios "$app" 0.2.0
refuses "another number" CFBundleVersion "${check[@]}" 7
for broken in 'del i["ITSAppUsesNonExemptEncryption"]|ITSAppUsesNonExemptEncryption' 'del i["NSLocalNetworkUsageDescription"]|NSLocalNetworkUsageDescription' \
  'i["UIDeviceFamily"] = [1]|UIDeviceFamily' 'i["DTSDKName"] = "iphoneos18.5"|iOS 26'; do
  archive
  change "${broken%|*}"
  refuses "an app with ${broken%|*}" "${broken#*|}" "${check[@]}"
done
archive
python3 -I "$here/testflight-app.py" ios "$lab/archive" 0.1.0 >/dev/null || fail "a good archive was refused"
python3 -I -c 'import plistlib, sys; plistlib.dump({}, open(sys.argv[1], "wb"))' "$lab/archive/Info.plist"
refuses "an archive that cannot be exported" ApplicationProperties python3 -I "$here/testflight-app.py" ios "$lab/archive" 0.1.0
archive
cp "$app/Info.plist" "$lab/outside.plist"
ln -sf "$lab/outside.plist" "$app/Info.plist"
refuses "an archive whose Info.plist leads elsewhere" "is a link" python3 -I "$here/testflight-app.py" ios "$lab/archive" 0.1.0
archive
rm "$app/Frameworks/Flutter.framework/PrivacyInfo.xcprivacy"
refuses "an app without Flutter's manifest" "privacy manifest of Flutter" "${check[@]}"

# Of the Mac.
bundle="$lab/FoldBots.app"
check=(python3 -I "$here/testflight-app.py" mac "$bundle" 0.1.0)
mac_app
"${check[@]}" >/dev/null || fail "a good Mac app was refused"
app="$bundle/Contents" # for `change`
for broken in 'del i["ITSAppUsesNonExemptEncryption"]|ITSAppUsesNonExemptEncryption' 'del i["NSLocalNetworkUsageDescription"]|NSLocalNetworkUsageDescription' \
  'del i["LSApplicationCategoryType"]|LSApplicationCategoryType' 'i["LSMinimumSystemVersion"] = "11.0"|LSMinimumSystemVersion' \
  'del i["LSMinimumSystemVersion"]|LSMinimumSystemVersion' 'i["CFBundleIconFile"] = ""|.icns' 'i["CFBundleShortVersionString"] = "0.2.0"|CFBundleShortVersionString'; do
  mac_app
  change "${broken%|*}"
  refuses "a Mac app with ${broken%|*}" "${broken#*|}" "${check[@]}"
done
# spoiled <what> <word of the reason> <command...>, in the folder Contents of a good one
spoiled() {
  local what="$1" word="$2"
  shift 2
  mac_app
  (cd "$bundle/Contents" && "$@")
  refuses "a Mac app $what" "$word" "${check[@]}"
}
spoiled "for one processor" "has to be for arm64 and x86_64" program MacOS/FoldBots 2 0x0100000C
spoiled "with a library for one processor" "App is for x86_64" program Frameworks/App.framework/Versions/A/App 6 0x01000007
spoiled "with another program in it" "does not know how to sign" program MacOS/helper 2 0x01000007 0x0100000C
spoiled "with a program among its libraries" "does not know how to sign" program Frameworks/App.framework/Versions/A/helper 2 0x01000007 0x0100000C
spoiled "with a library in another place" "does not know how to sign" program Resources/a.dylib 6 0x01000007 0x0100000C
FAT=64 spoiled "with another program in it, of the newer kind" "does not know how to sign" program MacOS/helper 2 0x01000007 0x0100000C
FAT=64 spoiled "with a library of the newer kind for one processor" "App is for" program Frameworks/App.framework/Versions/A/App 6 0x0100000C 0x0200000C
mac_app
FAT=64 program "$bundle/Contents/MacOS/FoldBots" 2 0x01000007 0x0100000C
"${check[@]}" >/dev/null || fail "a good Mac app of the newer kind was refused"
spoiled "with a file that only its owner reads" "not for everybody to read" chmod 600 Resources/Assets.car
spoiled "with a link out of it" "leads out of the app" ln -s ../../../archive Resources/out
spoiled "with a link to a place of the machine" "leads out of the app" ln -s /etc/hosts Resources/out
spoiled "without the largest icons" "no icon in an .icns" rm Resources/AppIcon.icns
spoiled "without Flutter's manifest" "privacy manifest of Flutter" rm Frameworks/FlutterMacOS.framework/Versions/A/Resources/PrivacyInfo.xcprivacy
mac_app
mv "$bundle/Contents" "$lab/elsewhere" && ln -s "$lab/elsewhere" "$bundle/Contents"
refuses "a Mac app that is a link" "is a link" "${check[@]}"
}
apps &
parts+=("$!")

### The owner's script

home="$lab/home"
mkdir -p "$home/Downloads"
cat >"$lab/gh/gh-setup" <<'STAND'
#!/usr/bin/env bash
# Keeps what it is given in files, and every argument.
set -euo pipefail
printf '%s\n' "$*" >>"$GH_LAB/arguments"
case "$1 $2" in
  "secret set") if [ "${GH_LOSES-}" = "$3" ]; then cat >/dev/null; else cat >"$GH_LAB/secret-$3"; fi ;;
  "secret list") for file in "$GH_LAB"/secret-*; do echo "${file##*secret-}"; sleep 0.02; done ;;
  "secret delete") rm "$GH_LAB/secret-$3" ;;
  "variable set") [ "$3" = TESTFLIGHT ] && file=variable || file="variable-$3"; echo "$7" >"$GH_LAB/$file" ;;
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
  IOS_PROFILE="$(cat "$lab/setup/secret-IOS_PROFILE")" "$here/testflight-send.sh" sign ios "$lab/archive" 0.1.0 2>&1)" || fail "what the setup gave does not sign: $said"
clean

# The Mac, after it: two certificates of a new request, a profile, and nothing else.
"${owner_runs[@]}" begin >/dev/null
for one in Application Installer; do certificate "own_$one" "/CN=3rd Party Mac Developer $one: $owner ($team)/OU=$team/O=$owner" "$request"; done
mac_profile own_mac own_Application
mac_profile own_wrong own_Installer
given_mac="$lab/given-mac"
mkdir "$given_mac"
others="$(cd "$lab/setup" && sha256sum secret-* variable)"
finish_mac=("${owner_runs[@]}" finish-mac "$given_mac")
refuses "a folder without the profile of the Mac" "no profile" "${finish_mac[@]}"
cp "$apple/own_mac.provisionprofile" "$given_mac/"
refuses "a folder without the certificates of the Mac" "Mac App Distribution (.cer)" "${finish_mac[@]}"
cp "$apple/own_Application.cer" "$given_mac/a.cer"
refuses "a folder without the certificate of the installer" "Mac Installer Distribution (.cer)" "${finish_mac[@]}"
cp "$apple/own_Application.cer" "$given_mac/b.cer"
refuses "two certificates of one kind" "more than one certificate" "${finish_mac[@]}"
cp "$apple/own.cer" "$given_mac/b.cer"
refuses "the certificate of iOS for the Mac" "of another kind" "${finish_mac[@]}"
cp "$apple/installer_mac.cer" "$given_mac/b.cer"
refuses "a certificate of the installer of another request" "of another request" "${finish_mac[@]}"
cp "$apple/own_Installer.cer" "$given_mac/b.cer"
cp "$apple/own_wrong.provisionprofile" "$given_mac/own_mac.provisionprofile"
refuses "a profile of the installer's certificate" "of another certificate" "${finish_mac[@]}"
cp "$apple/own_mac.provisionprofile" "$given_mac/"
mv "$lab/setup/secret-ASC_KEY_P8" "$lab/kept-key"
refuses "a Mac app before the key is there" "has no ASC_KEY_P8" "${finish_mac[@]}"
mv "$lab/kept-key" "$lab/setup/secret-ASC_KEY_P8"
: >"$lab/setup/policies"
refuses "an environment that is not kept to main" "more than main" "${finish_mac[@]}"
echo "branch main" >"$lab/setup/policies"
same "what GitHub has of the Mac before all was right" "" "$(cd "$lab/setup" && find . -name '*MAC*')"
refuses "a secret that GitHub lost" "GitHub does not show MAC_PROFILE" env GH_LOSES=MAC_PROFILE "${finish_mac[@]}"
[ -f "$home/.config/foldbots/testflight/key.pem" ] || fail "the key went before GitHub had all"
[ ! -e "$lab/setup/variable-TESTFLIGHT_MAC" ] || fail "the Mac app was turned on before GitHub had all"
said="$("${finish_mac[@]}" 2>&1 </dev/null)" || fail "finish-mac failed: $said"
same "what GitHub has more" "secret-MAC_CERTIFICATE_P12 secret-MAC_CERTIFICATE_PASSWORD secret-MAC_PROFILE variable-TESTFLIGHT_MAC " \
  "$(cd "$lab/setup" && find . -name '*MAC*' | sed 's|^./||' | sort | tr '\n' ' ')"
same "what is of the iOS app and of the key" "$others" "$(cd "$lab/setup" && sha256sum secret-[AI]* variable)"
same "the variable of the Mac" on "$(cat "$lab/setup/variable-TESTFLIGHT_MAC")"
[ -z "$(ls -A "$home/.config/foldbots/testflight")" ] || fail "the key of the Mac's certificates is still on the computer"
for word in "$(cat "$lab/setup/secret-MAC_CERTIFICATE_PASSWORD")" "$team" "$owner"; do
  if grep -qF -- "$word" <<<"$said" || grep -qF -- "$word" "$lab/setup/arguments"; then fail "finish-mac shows a secret"; fi
done
mac_app
said="$("${runner[@]}" MAC_CERTIFICATE_P12="$(cat "$lab/setup/secret-MAC_CERTIFICATE_P12")" MAC_CERTIFICATE_PASSWORD="$(cat "$lab/setup/secret-MAC_CERTIFICATE_PASSWORD")" \
  MAC_PROFILE="$(cat "$lab/setup/secret-MAC_PROFILE")" "$here/testflight-send.sh" sign mac "$lab/FoldBots.app" 0.1.0 2>&1)" || fail "what the setup gave does not sign the Mac app: $said"
clean

# A certificate that was there already, and a team key: both ask, and show nothing. A terminal is not needed.
rm "$given/distribution.cer" "$given/ApiKey_KEY1234567.p8"
cp "$apple/ours.p12" "$given/theirs.p12"
cp "$apple/good.mobileprovision" "$given/own.mobileprovision"
openssl genpkey -algorithm EC -pkeyopt ec_paramgen_curve:P-256 -out "$given/AuthKey_KEY1234567.p8" 2>/dev/null
"${owner_runs[@]}" begin >/dev/null # for another certificate, which is on its way
refuses "a wrong password" "does not open with this password" sh -c 'echo wrong | "$@"' x "${owner_runs[@]}" finish "$given"
printf 'made-up\n01234567-89ab-cdef-0123-456789abcdef\n' | "${owner_runs[@]}" finish "$given" >"$lab/said" 2>&1 || fail "a .p12 and a team key were refused: $(cat "$lab/said")"
if grep -qE '01234567-|made-up$' "$lab/said"; then fail "what was typed is shown"; fi
[ -f "$home/.config/foldbots/testflight/key.pem" ] || fail "a .p12 took away the key of another certificate"
same "the issuer" 01234567-89ab-cdef-0123-456789abcdef "$(cat "$lab/setup/secret-ASC_ISSUER_ID")"

### The workflows

python3 -I - <<'PY' || : >"$failure"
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
jobs = dict(re.findall(r"(?m)^  ([\w-]+):\n((?:(?:    .*)?\n)+)", flow[flow.index("\njobs:\n") + 7:] + "\n"))
if list(jobs) != ["plan", "build", "send", "plan-mac", "build-mac", "send-mac"]:
    sys.exit(f"FAIL testflight.yml has other jobs than the cases below know: {list(jobs)}")
for name, job in jobs.items():
    may = {"send": r"(IOS_CERTIFICATE_P12|IOS_CERTIFICATE_PASSWORD|IOS_PROFILE|ASC_\w+)", "send-mac": r"MAC_\w+"}.get(name)
    if any(not (may and re.fullmatch(may, one)) for one in re.findall(r"secrets\.(\w+)", job)) or ("environment:" in job) != bool(may):
        wrong.append(f"testflight.yml gives the job {name} a secret that is not for it")
    # Each app goes its own way: nothing of one waits for the other.
    if any(one.endswith("-mac") != name.endswith("-mac") for one in re.findall(r"[\w-]+", " ".join(re.findall(r"needs: (.*)", job))) + re.findall(r"needs\.([\w-]+)", job)):
        wrong.append(f"the job {name} waits for the other app")
# What starts it: main of this repository, after a push, and nothing that a fork or another branch can make.
asked = " ".join(re.search(r"if: &after-ci >-\n((?:      .*\n)+)", jobs["plan"])[1].split())
if asked != ("github.ref == 'refs/heads/main' && (github.event_name == 'workflow_dispatch' || ( github.event.workflow_run.conclusion == 'success' && "
             "github.event.workflow_run.event == 'push' && github.event.workflow_run.head_branch == 'main' && "
             "startsWith(github.event.workflow_run.path, '.github/workflows/ci.yml') && "
             "github.event.workflow_run.head_repository.full_name == github.repository))"):
    wrong.append(f"testflight.yml starts in another way than the cases know: {asked}")
# Nobody may write with the token, and no step of git keeps it.
reads = "permissions: &reads\n      contents: read\n      actions: read # which run was the last that sent\n    outputs:"
if reads not in jobs["plan"] or "\npermissions:\n  contents: read\n\n" not in flow or sorted(re.findall(r"permissions:(.*)", flow)) != ["", " &reads"] + [" *reads"] * 3 \
        or any("permissions: *reads\n" not in jobs[name] for name in ("send", "plan-mac", "send-mac")):
    wrong.append("testflight.yml gives a job other permissions than to read")
for name in "testflight.yml", "apple.yml", "apple-build.yml":
    taken = re.findall(r"uses: actions/checkout@.*\n((?:          .*\n|        with:\n)*)", flows[name])
    if not taken or len(taken) != flows[name].count("actions/checkout@") or any("          persist-credentials: false\n" not in one for one in taken):
        wrong.append(f"{name} leaves the token of GitHub in a checkout")
    if name != "testflight.yml" and re.findall(r"permissions:(?:.*\n(?:  .*\n)*)", flows[name]) != ["permissions:\n  contents: read\n"]:
        wrong.append(f"{name} has other permissions than to read")
# The environment is what keeps the secrets to main. Another name would be a new one, open to all.
if re.findall(r"environment:.*", flow) != ["environment: testflight"] * 2:
    wrong.append("the two jobs that send are not in the environment testflight")
if "pull_request" in flow or "secrets: inherit" in flow or re.search(r"secrets[^.\w]*\[", flow):
    wrong.append("testflight.yml gives a secret to more than its two jobs")
send, sends_mac = jobs["send"], jobs["send-mac"]
# Its one text of its own is the proof, whose cases are above.
if sorted(re.findall(r"run: (?!tar )(\S+)", send)) != ["scripts/testflight-due.sh"] + ["scripts/testflight-send.sh"] * 3 + ["|"]:
    wrong.append("the job send runs something else than its scripts")
if re.findall(r"run: (.*)", sends_mac) != ['scripts/testflight-send.sh sign mac "$RUNNER_TEMP/built/FoldBots.app" "$VERSION"', "scripts/testflight-send.sh send mac"]:
    wrong.append("the job send-mac runs something else than its scripts")
if re.findall(r"- (?:\*(\S+)|name: (.*))", sends_mac) != [("checkout", ""), ("proof", ""), ("due", ""), ("download", ""), ("open", ""), ("", "Sign"), ("", "Send the Mac app to TestFlight"), ("clean", "")]:
    wrong.append("the job send-mac has other steps than the job send")
if "steps: *plan\n" not in jobs["plan-mac"] or "if: *after-ci\n" not in jobs["plan-mac"]:
    wrong.append("the Mac app is asked for in another way than the iOS app")
for job in jobs["plan"], send:
    if not 0 <= job.find("name: The commit is of main") < job.index("run: scripts/"):
        wrong.append("a script of the commit runs before it is proven to be of main")
if "if: always() && steps.main.outcome == 'success'" not in send:
    wrong.append("the cleaning runs a script of a commit that may not be of main")
queues = re.findall(r"group: \$\{\{ github.event_name == 'workflow_dispatch' && !inputs.send && '(testflight-[\w-]*try-\w+)' \|\| '(testflight-[\w-]+)' \}\}", flow)
if len(queues) != 4 or len({one for queue in queues for one in queue}) != 8:
    wrong.append("a try by hand that sends nothing, or the other app, shares a queue with what is sent")
if "- name: Send to TestFlight\n" not in send or "- name: Send the Mac app to TestFlight\n" not in sends_mac or "run-name: TestFlight ${{" not in flow:
    wrong.append("scripts/testflight-due.sh finds a run by its name and by its steps, and one of them has another name now")
sys.exit("\n".join("FAIL " + one for one in wrong) or 0)
PY

for part in "${parts[@]}"; do wait "$part" || fail "a part of the cases ended in the middle"; done
[ ! -e "$failure" ] || exit 1
echo "testflight: every case holds"

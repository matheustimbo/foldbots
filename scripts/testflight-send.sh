#!/usr/bin/env bash
# Signs the iOS app and sends it to TestFlight, in the one job that has the secrets (.github/workflows/testflight.yml).
# It takes the app as another job built it, and runs nothing of it.
#
#   scripts/testflight-send.sh sign <Runner.xcarchive> <version>   IOS_CERTIFICATE_P12, IOS_CERTIFICATE_PASSWORD, IOS_PROFILE
#   scripts/testflight-send.sh send                                ASC_KEY_ID, ASC_KEY_P8, and ASC_ISSUER_ID of a team key
#   scripts/testflight-send.sh clean                               takes away the keychain, the keys and all the rest
#
# `sign` and `send` take away what is secret when they end, however they end. `clean` is for a job that was cut.
# What Apple's tools say names the account, so it goes to a file, and scripts/testflight-hide.py shows the errors of it.
# It is written for the bash 3.2 of a Mac.
set -euo pipefail
umask 077
here="$(cd "$(dirname "$0")" && pwd)"
work="${RUNNER_TEMP:?}/foldbots-testflight"
keychain="$work/signing.keychain-db"
hidden="$work/hidden"
ipa="$work/out/FoldBots.ipa"

stop() { printf 'FAIL %s\n' "$@" >&2; exit 1; }

quietly() {
  local wrong="$1" log="$work/said"
  shift
  if ! "$@" >"$log" 2>&1 </dev/null; then
    python3 -I "$here/testflight-hide.py" "$log" "$hidden" >&2
    stop "$wrong"
  fi
}

# From here on GitHub hides it too, in every line of this job.
hide() {
  [ -n "$1" ] || return 0
  printf '%s\n' "$1" >>"$hidden"
  [ -z "${GITHUB_ACTIONS:-}" ] || printf '::add-mask::%s\n' "$1"
}

need() {
  local name missing=
  for name in "$@"; do [ -n "${!name:-}" ] || missing="$missing $name"; done
  [ -z "$missing" ] || stop "the environment testflight has no$missing. Run scripts/testflight-setup.sh (docs/testflight.md)"
}

# The one profile that this script puts where Xcode looks has a name of its own there.
forget_signing() {
  if [ -e "$keychain" ]; then security delete-keychain "$keychain" >/dev/null 2>&1 || true; fi
  rm -f "${HOME:?}/Library/Developer/Xcode/UserData/Provisioning Profiles/foldbots-testflight.mobileprovision"
  rm -f "${RUNNER_TEMP:?}/foldbots-testflight/signing.keychain-db" "${RUNNER_TEMP:?}/foldbots-testflight/certificate.p12" \
    "${RUNNER_TEMP:?}/foldbots-testflight/profile" "${RUNNER_TEMP:?}/foldbots-testflight/profile.plist"
}
forget_key() { rm -rf "${RUNNER_TEMP:?}/foldbots-testflight/keys"; }
forget_all() { rm -rf "${RUNNER_TEMP:?}/foldbots-testflight"; }

sign() {
  local archive="$1" version="$2" app number identity password part
  need IOS_CERTIFICATE_P12 IOS_CERTIFICATE_PASSWORD IOS_PROFILE
  app="$archive/Products/Applications/Runner.app"
  [ -d "$app" ] || stop "there is no app in the archive"
  python3 -I "$here/testflight-app.py" "$archive" "$version" >/dev/null
  [ ! -e "$work" ] || stop "$work is there already: scripts/testflight-send.sh clean"
  mkdir -p "$work/out" "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"
  trap forget_signing EXIT
  trap 'exit 1' INT TERM HUP

  base64 -d <<<"$IOS_CERTIFICATE_P12" >"$work/certificate.p12" 2>/dev/null || stop "IOS_CERTIFICATE_P12 is not base64"
  base64 -d <<<"$IOS_PROFILE" >"$work/profile" 2>/dev/null || stop "IOS_PROFILE is not base64"
  security cms -D -i "$work/profile" >"$work/profile.plist" 2>/dev/null || stop "IOS_PROFILE is not a profile"
  python3 -I "$here/testflight-profile.py" "$work" <"$work/profile.plist"
  if [ -n "${GITHUB_ACTIONS:-}" ]; then sed 's/^/::add-mask::/' "$hidden"; fi

  password="$(openssl rand -hex 24)"
  quietly "the keychain of this run was not made" security create-keychain -p "$password" "$keychain"
  quietly "the keychain of this run was not made" security set-keychain-settings -lut 3600 "$keychain"
  quietly "the keychain of this run did not open" security unlock-keychain -p "$password" "$keychain"
  quietly "the certificate did not open. Its password is IOS_CERTIFICATE_PASSWORD" \
    security import "$work/certificate.p12" -k "$keychain" -f pkcs12 -P "$IOS_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
  quietly "the key of the certificate may not be used" \
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain"
  # The machine is of this run alone, and has no other keychain to look in but the system's own.
  quietly "the keychain of this run was not found" security list-keychains -d user -s "$keychain"
  identity="$(cat "$work/certificate")"
  security find-identity -v -p codesigning "$keychain" >"$work/said" 2>&1 || true
  grep -q "$identity" "$work/said" ||
    stop "the certificate is not the one of the profile, has expired or was revoked. docs/testflight.md says how to renew it"
  hide "$(sed -n "s/.*$identity \"\(.*\)\".*/\1/p" "$work/said" | head -1)"

  number="$("$here/testflight-number.sh")"
  python3 -I - "$app/Info.plist" "$archive/Info.plist" "$number" <<'PY'
import pathlib, plistlib, sys
for path, inner in ((sys.argv[1], None), (sys.argv[2], "ApplicationProperties")):
    path = pathlib.Path(path)
    whole = plistlib.loads(path.read_bytes())
    (whole[inner] if inner else whole)["CFBundleVersion"] = sys.argv[3]
    path.write_bytes(plistlib.dumps(whole))
PY

  # What is made from here on goes into the package, where everybody may read it. The folder around it stays closed.
  umask 022
  # Inside out. The archive has no signature, and exporting one keeps the entitlements that it finds: none.
  install -m 644 "$work/profile" "$app/embedded.mobileprovision"
  for part in "$app"/Frameworks/*; do
    [ -e "$part" ] || continue
    quietly "$(basename "$part") was not signed" codesign --force --sign "$identity" --keychain "$keychain" --timestamp=none "$part"
  done
  quietly "the app was not signed" \
    codesign --force --sign "$identity" --keychain "$keychain" --timestamp=none --entitlements "$work/entitlements.plist" "$app"
  install -m 600 "$work/profile" "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/foldbots-testflight.mobileprovision"
  quietly "Xcode did not make the package" \
    xcodebuild -exportArchive -archivePath "$archive" -exportPath "$work/exported" -exportOptionsPlist "$work/options.plist"
  umask 077

  # What goes to Apple is what counts, so it is opened again.
  set -- "$work"/exported/*.ipa
  [ "$#" = 1 ] && [ -f "$1" ] || stop "Xcode made no package, or more than one"
  mkdir "$work/opened"
  quietly "the package does not open" unzip -q "$1" -d "$work/opened"
  app="$work/opened/Payload/Runner.app"
  python3 -I "$here/testflight-app.py" "$app" "$version" "$number"
  quietly "the signature of the package is not whole" codesign --verify --deep --strict "$app"
  codesign -d --entitlements - --xml "$app" >"$work/entitled.plist" 2>/dev/null || stop "the package has no entitlements"
  python3 -I - "$work/entitlements.plist" "$work/entitled.plist" <<'PY' || stop "the package was signed with other entitlements than ours"
import plistlib, sys
ours, theirs = (plistlib.load(open(path, "rb")) for path in sys.argv[1:])
# Xcode may write down the app's own group of the Keychain, which it has without saying so.
if theirs.get("keychain-access-groups") == [ours["application-identifier"]]:
    del theirs["keychain-access-groups"]
sys.exit(ours != theirs)
PY
  mv "$1" "$ipa"
  echo "ok signed: $version ($number)"
  [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "Signed: FoldBots $version ($number)" >>"$GITHUB_STEP_SUMMARY"
}

send() {
  local file issuer subject
  need ASC_KEY_ID ASC_KEY_P8
  [[ "$ASC_KEY_ID" =~ ^[A-Za-z0-9]+$ ]] || stop "ASC_KEY_ID is not the id of a key"
  [ -f "$ipa" ] || stop "nothing was signed"
  trap forget_key EXIT
  trap 'exit 1' INT TERM HUP
  mkdir -p "$work/keys"
  hide "$ASC_KEY_ID"
  if [ -n "${ASC_ISSUER_ID:-}" ]; then
    file="AuthKey_$ASC_KEY_ID.p8" issuer="$ASC_ISSUER_ID" subject=
    hide "$issuer"
  else
    # The key of one person has no issuer. altool asks for one all the same, and does not use it.
    file="ApiKey_$ASC_KEY_ID.p8" issuer=00000000-0000-0000-0000-000000000000 subject=user
  fi
  printf '%s\n' "$ASC_KEY_P8" >"$work/keys/$file"
  export API_PRIVATE_KEYS_DIR="$work/keys"
  quietly "Apple did not take the build. docs/testflight.md says what the usual errors mean" \
    xcrun altool --upload-app -f "$ipa" --platform ios --api-key "$ASC_KEY_ID" --api-issuer "$issuer" \
    ${subject:+--api-key-subject "$subject"}
  # It has been known to fail and say that it went well.
  if grep -qE 'UPLOAD FAILED|(^|[^A-Za-z])ERROR([^A-Za-z]|$)' "$work/said"; then
    python3 -I "$here/testflight-hide.py" "$work/said" "$hidden" >&2
    stop "Apple did not take the build. docs/testflight.md says what the usual errors mean"
  fi
  echo "ok sent. Apple works on it for some minutes, and then it is in the TestFlight app"
  [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "Sent to TestFlight." >>"$GITHUB_STEP_SUMMARY"
}

clean() {
  forget_signing || true
  forget_all || true
  [ ! -e "$work" ] || stop "something of the signing is still on this machine"
  echo "ok nothing of the signing is left"
}

case "${1-}:$#" in
  sign:3) sign "$2" "$3" ;;
  send:1) send ;;
  clean:1) clean ;;
  *) stop "usage: sign <archive> <version>, send, or clean" ;;
esac

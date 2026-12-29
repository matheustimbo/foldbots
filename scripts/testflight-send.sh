#!/usr/bin/env bash
# Signs an app and sends it to TestFlight, in the jobs that have the secrets (.github/workflows/testflight.yml).
# It takes the app as another job built it, and runs nothing of it.
#
#   scripts/testflight-send.sh sign ios <Runner.xcarchive> <version>   IOS_CERTIFICATE_P12, IOS_CERTIFICATE_PASSWORD, IOS_PROFILE
#   scripts/testflight-send.sh sign mac <FoldBots.app> <version>       MAC_CERTIFICATE_P12, MAC_CERTIFICATE_PASSWORD, MAC_PROFILE
#   scripts/testflight-send.sh send ios|mac                            ASC_KEY_ID, ASC_KEY_P8, and ASC_ISSUER_ID of a team key
#   scripts/testflight-send.sh clean                                   takes away the keychain, the keys and all the rest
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
# The package of each: Apple takes an .ipa for iOS, and an installer package for the Mac.
package() { case "$1" in ios) echo "$work/out/FoldBots.ipa" ;; mac) echo "$work/out/FoldBots.pkg" ;; esac; }
forget_key() { rm -rf "${RUNNER_TEMP:?}/foldbots-testflight/keys"; }
forget_all() { rm -rf "${RUNNER_TEMP:?}/foldbots-testflight"; }

sign() {
  local kind="$1" built="$2" version="$3" of app inside embedded number identity installer='' password part
  case "$kind" in
    ios) of=IOS app="$built/Products/Applications/Runner.app" inside="$built/Products/Applications/Runner.app" embedded=embedded.mobileprovision ;;
    mac) of=MAC app="$built" inside="$built/Contents" embedded=embedded.provisionprofile ;;
  esac
  local p12="${of}_CERTIFICATE_P12" opens="${of}_CERTIFICATE_PASSWORD" profile="${of}_PROFILE"
  need "$p12" "$opens" "$profile"
  [ -d "$app" ] || stop "there is no app in $(basename "$built")"
  python3 -I "$here/testflight-app.py" "$kind" "$built" "$version" >/dev/null
  [ ! -e "$work" ] || stop "$work is there already: scripts/testflight-send.sh clean"
  mkdir -p "$work/out" "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles"
  trap forget_signing EXIT
  trap 'exit 1' INT TERM HUP

  base64 -d <<<"${!p12}" >"$work/certificate.p12" 2>/dev/null || stop "$p12 is not base64"
  base64 -d <<<"${!profile}" >"$work/profile" 2>/dev/null || stop "$profile is not base64"
  security cms -D -i "$work/profile" >"$work/profile.plist" 2>/dev/null || stop "$profile is not a profile"
  python3 -I "$here/testflight-profile.py" "$kind" "$work" <"$work/profile.plist"
  if [ -n "${GITHUB_ACTIONS:-}" ]; then sed 's/^/::add-mask::/' "$hidden"; fi

  password="$(openssl rand -hex 24)"
  quietly "the keychain of this run was not made" security create-keychain -p "$password" "$keychain"
  quietly "the keychain of this run was not made" security set-keychain-settings -lut 3600 "$keychain"
  quietly "the keychain of this run did not open" security unlock-keychain -p "$password" "$keychain"
  quietly "the certificate did not open. Its password is $opens" \
    security import "$work/certificate.p12" -k "$keychain" -f pkcs12 -P "${!opens}" \
    -T /usr/bin/codesign -T /usr/bin/productsign
  quietly "the key of the certificate may not be used" \
    security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain"
  # The machine is of this run alone, and has no other keychain to look in but the system's own.
  quietly "the keychain of this run was not found" security list-keychains -d user -s "$keychain"
  identity="$(cat "$work/certificate")"
  security find-identity -v -p codesigning "$keychain" >"$work/said" 2>&1 || true
  grep -q "$identity" "$work/said" ||
    stop "the certificate is not the one of the profile, has expired or was revoked. docs/testflight.md says how to renew it"
  hide "$(sed -n "s/.*$identity \"\(.*\)\".*/\1/p" "$work/said" | head -1)"
  if [ "$kind" = mac ]; then
    # It signs packages and no code, so it is not among those above.
    security find-identity -v "$keychain" >"$work/said" 2>&1 || true
    installer="$(sed -n 's/.* \([0-9A-F]\{40\}\) "3rd Party Mac Developer Installer: .*/\1/p' "$work/said" | sort -u)"
    [ -n "$installer" ] || stop "the certificate of the installer is missing, has expired or was revoked. docs/testflight.md says how to renew it"
    [ "$(wc -l <<<"$installer")" -eq 1 ] || stop "there is more than one certificate of the installer"
    hide "$installer"
    hide "$(sed -n 's/.*"\(3rd Party Mac Developer Installer: .*\)".*/\1/p' "$work/said" | head -1)"
  fi

  number="$("$here/testflight-number.sh")"
  python3 -I - "$number" "$inside/Info.plist" "$built/Info.plist" <<'PY'
import pathlib, plistlib, sys
# Only an archive has the second one.
for path, inner in ((pathlib.Path(sys.argv[2]), None), (pathlib.Path(sys.argv[3]), "ApplicationProperties")):
    if inner and not path.is_file():
        continue
    whole = plistlib.loads(path.read_bytes())
    (whole[inner] if inner else whole)["CFBundleVersion"] = sys.argv[1]
    path.write_bytes(plistlib.dumps(whole))
PY

  # What is made from here on goes into the package, where everybody may read it. The folder around it stays closed.
  umask 022
  # Inside out. The archive has no signature, and exporting one keeps the entitlements that it finds: none.
  install -m 644 "$work/profile" "$inside/$embedded"
  if [ "$kind" = mac ]; then
    # Apple refuses a package with a file that a Mac marked as one from outside. Only a file that may be written loses a mark.
    chmod -R u+w "$app"
    quietly "the attributes of the files were not taken away" xattr -cr "$app"
  fi
  for part in "$inside"/Frameworks/*; do
    [ -e "$part" ] || continue
    quietly "$(basename "$part") was not signed" codesign --force --sign "$identity" --keychain "$keychain" --timestamp=none "$part"
  done
  quietly "the app was not signed" \
    codesign --force --sign "$identity" --keychain "$keychain" --timestamp=none --entitlements "$work/entitlements.plist" "$app"

  # What goes to Apple is what counts, so it is opened again.
  if [ "$kind" = ios ]; then
    install -m 600 "$work/profile" "$HOME/Library/Developer/Xcode/UserData/Provisioning Profiles/foldbots-testflight.mobileprovision"
    quietly "Xcode did not make the package" \
      xcodebuild -exportArchive -archivePath "$built" -exportPath "$work/exported" -exportOptionsPlist "$work/options.plist"
    umask 077
    set -- "$work"/exported/*.ipa
    [ "$#" = 1 ] && [ -f "$1" ] || stop "Xcode made no package, or more than one"
    mkdir "$work/opened"
    quietly "the package does not open" unzip -q "$1" -d "$work/opened"
    app="$work/opened/Payload/Runner.app"
  else
    set -- "$work/FoldBots.pkg"
    quietly "the package was not made" productbuild --component "$app" /Applications "$work/unsigned.pkg"
    # Apart, for productsign takes a certificate by its SHA-1. A name may have an accent, which two tools may write in two ways.
    quietly "the package was not signed" \
      productsign --sign "$installer" --keychain "$keychain" --timestamp=none "$work/unsigned.pkg" "$1"
    quietly "the package is not signed" pkgutil --check-signature "$1"
    grep -qF "3rd Party Mac Developer Installer: " "$work/said" || stop "the package is signed by another certificate"
    quietly "the package does not open" pkgutil --expand-full "$1" "$work/opened"
    # The one app in it, wherever the package keeps it.
    app="$(find "$work/opened" -type f -path "*/Contents/$embedded")"
    [ -n "$app" ] && [ "$(wc -l <<<"$app")" -eq 1 ] || stop "the package has no app with a profile, or more than one"
    app="${app%/Contents/*}"
    # Only here: opened with a closed umask, no file of it would be for everybody to read.
    umask 077
  fi
  python3 -I "$here/testflight-app.py" "$kind" "$app" "$version" "$number"
  quietly "the signature of the package is not whole" codesign --verify --deep --strict "$app"
  codesign -d --entitlements - --xml "$app" >"$work/entitled.plist" 2>/dev/null || stop "the package has no entitlements"
  python3 -I - "$work/entitlements.plist" "$work/entitled.plist" <<'PY' || stop "the package was signed with other entitlements than ours"
import plistlib, sys
ours, theirs = (plistlib.load(open(path, "rb")) for path in sys.argv[1:])
# Xcode may write down the app's own group of the Keychain, which it has without saying so.
if theirs.get("keychain-access-groups") == [ours.get("application-identifier")]:
    del theirs["keychain-access-groups"]
sys.exit(ours != theirs)
PY
  mv "$1" "$(package "$kind")"
  echo "ok signed: $kind $version ($number)"
  [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "Signed: FoldBots $version ($number), $kind" >>"$GITHUB_STEP_SUMMARY"
}

send() {
  local kind="$1" platform file issuer subject
  case "$kind" in ios) platform=ios ;; mac) platform=macos ;; esac
  need ASC_KEY_ID ASC_KEY_P8
  [[ "$ASC_KEY_ID" =~ ^[A-Za-z0-9]+$ ]] || stop "ASC_KEY_ID is not the id of a key"
  [ -f "$(package "$kind")" ] || stop "nothing was signed"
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
    xcrun altool --upload-app -f "$(package "$kind")" --platform "$platform" --api-key "$ASC_KEY_ID" --api-issuer "$issuer" \
    ${subject:+--api-key-subject "$subject"}
  # It has been known to fail and say that it went well.
  if grep -qE 'UPLOAD FAILED|(^|[^A-Za-z])ERROR([^A-Za-z]|$)' "$work/said"; then
    python3 -I "$here/testflight-hide.py" "$work/said" "$hidden" >&2
    stop "Apple did not take the build. docs/testflight.md says what the usual errors mean"
  fi
  echo "ok sent. Apple works on it for some minutes, and then it is in the TestFlight app"
  [ -z "${GITHUB_STEP_SUMMARY:-}" ] || echo "Sent to TestFlight: $kind." >>"$GITHUB_STEP_SUMMARY"
}

clean() {
  forget_signing || true
  forget_all || true
  [ ! -e "$work" ] || stop "something of the signing is still on this machine"
  echo "ok nothing of the signing is left"
}

case "${1-}:${2-}:$#" in
  sign:ios:4 | sign:mac:4) sign "$2" "$3" "$4" ;;
  send:ios:2 | send:mac:2) send "$2" ;;
  clean::1) clean ;;
  *) stop "usage: sign ios|mac <app> <version>, send ios|mac, or clean" ;;
esac

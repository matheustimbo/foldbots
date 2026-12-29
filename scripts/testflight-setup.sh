#!/usr/bin/env bash
# Sets up TestFlight for this repository, on a computer of the owner's with gh signed in. docs/testflight.md has the steps
# around it, on Apple's pages.
#
#   scripts/testflight-setup.sh begin                 makes the request for a certificate, in Downloads, to give to Apple
#   scripts/testflight-setup.sh finish <folder>       takes what Apple gave, checks it, and hands it to GitHub
#   scripts/testflight-setup.sh finish-mac <folder>   the same for the Mac app, after the other
#
# The folder has three files and no other of their kinds: the certificate (.cer), the profile (.mobileprovision) and the
# key (.p8). Where the account has no room for a certificate more, one that is there comes as a .p12 in place of the .cer,
# and its password is asked for.
#
# For the Mac the folder has two certificates (.cer), of the app and of its installer, both from the request of `begin`,
# and the profile (.provisionprofile). The key that GitHub has already sends the Mac app too: it is not asked for, and
# nothing of the iOS app is touched.
#
# A secret comes from a file or from the keyboard, is never shown, and goes to gh by its standard input: never by an
# argument, which other programs of this computer could read. The key of the certificate is made here, and stays in
# ~/.config/foldbots/testflight until GitHub has it. Nothing here asks Apple anything.
set -euo pipefail
umask 077
here="$(cd "$(dirname "$0")" && pwd)"
repo="${FOLDBOTS_REPOSITORY:-matheustimbo/foldbots}"
kept="$HOME/.config/foldbots/testflight"
request="FoldBots.certSigningRequest"

stop() { printf 'FAIL %s\n' "$@" >&2; exit 1; }

begin() {
  local shown="$kept/$request"
  mkdir -p "$kept"
  # A second time gives the same request: the certificate of the first may be on its way.
  if [ ! -f "$kept/key.pem" ] || [ ! -f "$kept/$request" ]; then
    openssl req -new -newkey rsa:2048 -nodes -sha256 -subj "/CN=FoldBots TestFlight" \
      -keyout "$kept/key.pem" -out "$kept/$request" >/dev/null 2>&1 || stop "openssl did not make the request"
  fi
  # Where a person finds it in the window of a browser. The folder of the key is hidden.
  [ ! -d "$HOME/Downloads" ] || shown="$HOME/Downloads/$request"
  [ "$shown" = "$kept/$request" ] || cp "$kept/$request" "$shown"
  echo "ok give this file to Apple, under Certificates > +. docs/testflight.md says which kind:"
  echo "   $shown"
  echo "   It has no secret. The key that belongs to it stays on this computer, in $kept."
}

# one <folder> <pattern...>: the only file of a kind, or nothing.
one() {
  local folder="$1" found='' pattern file
  shift
  for pattern in "$@"; do
    for file in "$folder"/$pattern; do
      [ -f "$file" ] || continue
      [ -z "$found" ] || stop "$folder has more than one of $*. Leave there only those of FoldBots"
      found="$file"
    done
  done
  printf '%s' "$found"
}

decode_profile() {
  if command -v security >/dev/null; then security cms -D -i "$1"; else openssl smime -verify -noverify -inform DER -in "$1"; fi 2>/dev/null
}

open_lab() {
  mkdir -p "$kept"
  lab="$kept/lab"
  mkdir "$lab" 2>/dev/null || stop "another run is going. If there is none, one was killed: take away $lab"
  trap 'rm -rf "${HOME:?}/.config/foldbots/testflight/lab"' EXIT
  trap 'exit 1' INT TERM HUP
}

ours() { [ "$(openssl x509 -in "$1" -noout -pubkey)" = "$(openssl pkey -in "$lab/key.pem" -pubout)" ]; }
in_time() { openssl x509 -in "$1" -noout -checkend 0 >/dev/null; }

# profile_is_of ios|mac <profile> <certificate>
profile_is_of() {
  decode_profile "$2" >"$lab/profile.plist" || stop "the ${2##*.} is not a profile"
  python3 -I "$here/testflight-profile.py" "$1" "$lab" <"$lab/profile.plist"
  [ "$(openssl x509 -in "$3" -noout -fingerprint -sha1 | sed 's/.*=//; s/://g')" = "$(cat "$lab/certificate")" ] ||
    stop "the profile is of another certificate. Make one with the certificate of FoldBots"
}

gh_of_the_owner() {
  command -v gh >/dev/null || stop "gh is missing: https://cli.github.com"
  [ "$(gh api "repos/$repo" --jq .permissions.admin)" = true ] || stop "gh has to be signed in as an owner of $repo: gh auth login"
}
branches_allowed() { gh api "repos/$repo/environments/testflight/deployment-branch-policies" --jq '.branch_policies[] | "\(.type) \(.name)"'; }

# put_signing IOS|MAC <profile> <certificate> [<another to put beside it>]
put_signing() {
  local secret
  # The password only keeps the two together: whoever reads one secret reads the other.
  secret="$(openssl rand -hex 24)"
  FOLDBOTS_P12_PASSWORD="$secret" openssl pkcs12 -export -inkey "$lab/key.pem" -in "$3" ${4:+-certfile "$4"} -name "FoldBots TestFlight" \
    -keypbe PBE-SHA1-3DES -certpbe PBE-SHA1-3DES -macalg sha1 -passout env:FOLDBOTS_P12_PASSWORD -out "$lab/signing.p12" 2>/dev/null ||
    stop "openssl did not pack the certificate"
  openssl base64 -A -in "$lab/signing.p12" | put "$1_CERTIFICATE_P12"
  printf '%s' "$secret" | put "$1_CERTIFICATE_PASSWORD"
  openssl base64 -A -in "$2" | put "$1_PROFILE"
}

forget_request() { rm -f "${HOME:?}/.config/foldbots/testflight/key.pem" "${HOME:?}/.config/foldbots/testflight/FoldBots.certSigningRequest"; }

put() { gh secret set "$1" --repo "$repo" --env testflight >/dev/null || stop "GitHub did not take $1"; }

finish() {
  local folder="$1" lab certificate p12 profile key id issuer='' password policies names
  [ -d "$folder" ] || stop "there is no folder $folder"
  certificate="$(one "$folder" '*.cer')" p12="$(one "$folder" '*.p12')"
  profile="$(one "$folder" '*.mobileprovision')" key="$(one "$folder" 'ApiKey_*.p8' 'AuthKey_*.p8')"
  [ -n "$certificate$p12" ] || stop "$folder has no certificate (.cer)"
  [ -z "$certificate" ] || [ -z "$p12" ] || stop "$folder has a .cer and a .p12. Leave there only the one to use"
  [ -n "$profile" ] || stop "$folder has no profile (.mobileprovision)"
  [ -n "$key" ] || stop "$folder has no key with the name that Apple gave it (ApiKey_….p8)"

  open_lab
  if [ -n "$certificate" ]; then
    [ -f "$kept/key.pem" ] || stop "the key of this certificate is not on this computer. It is where 'begin' ran"
    cp "$kept/key.pem" "$lab/key.pem"
    openssl x509 -inform DER -in "$certificate" -out "$lab/certificate.pem" 2>/dev/null || stop "the .cer is not a certificate"
  else
    IFS= read -rsp "The password of the .p12 (it is not shown): " password && echo >&2
    openssl pkcs12 -in "$p12" -nodes -passin stdin -out "$lab/all.pem" <<<"$password" 2>/dev/null ||
      openssl pkcs12 -legacy -in "$p12" -nodes -passin stdin -out "$lab/all.pem" <<<"$password" 2>/dev/null ||
      stop "the .p12 does not open with this password"
    openssl pkey -in "$lab/all.pem" -out "$lab/key.pem" 2>/dev/null || stop "the .p12 has no key"
    openssl x509 -in "$lab/all.pem" -out "$lab/certificate.pem" 2>/dev/null || stop "the .p12 has no certificate"
  fi
  ours "$lab/certificate.pem" ||
    stop "the certificate is of another request. Make it from the file that 'begin' gave"
  grep -qE '(Apple|iPhone) Distribution' <<<"$(openssl x509 -in "$lab/certificate.pem" -noout -subject)" ||
    stop "the certificate is of another kind. It has to be an Apple Distribution one"
  in_time "$lab/certificate.pem" || stop "the certificate has expired"

  profile_is_of ios "$profile" "$lab/certificate.pem"

  openssl pkey -in "$key" -noout 2>/dev/null || stop "the .p8 is not a key"
  id="$(basename "$key" .p8)"
  case "$id" in
    AuthKey_*)
      echo "This is a key of the team, which reaches every app of the account. docs/testflight.md says when to use one."
      IFS= read -rsp "The Issuer ID, from the page of the keys (it is not shown): " issuer && echo >&2
      [[ "$issuer" =~ ^[0-9a-fA-F]{8}(-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}$ ]] || stop "this is not an Issuer ID"
      ;;
  esac
  id="${id#*_}"
  [[ "$id" =~ ^[A-Za-z0-9]+$ ]] || stop "the .p8 has not the name that Apple gave it"

  # The environment comes before the secrets, and is only for main: no other branch, and no pull request.
  gh_of_the_owner
  printf '%s' '{"deployment_branch_policy":{"protected_branches":false,"custom_branch_policies":true}}' |
    gh api -X PUT "repos/$repo/environments/testflight" --input - >/dev/null || stop "GitHub did not make the environment"
  policies="$(branches_allowed)"
  if [ -z "$policies" ]; then
    printf '%s' '{"name":"main","type":"branch"}' |
      gh api -X POST "repos/$repo/environments/testflight/deployment-branch-policies" --input - >/dev/null ||
      stop "GitHub did not keep the environment to main"
    policies="$(branches_allowed)"
  fi
  [ "$policies" = "branch main" ] ||
    stop "the environment testflight is open to more than main. Nothing was sent. Look in Settings > Environments > testflight"

  put_signing IOS "$profile" "$lab/certificate.pem"
  put ASC_KEY_P8 <"$key"
  printf '%s' "$id" | put ASC_KEY_ID
  if [ -n "$issuer" ]; then
    printf '%s' "$issuer" | put ASC_ISSUER_ID
  else
    # Whole, and then looked at: a grep that has found its line leaves, and with pipefail that fails who still writes.
    names="$(gh secret list --repo "$repo" --env testflight --json name --jq '.[].name')"
    ! grep -qx ASC_ISSUER_ID <<<"$names" || gh secret delete ASC_ISSUER_ID --repo "$repo" --env testflight >/dev/null || stop "the Issuer ID of before is still there"
  fi
  # Last: until it is on, a merge sends nothing.
  gh variable set TESTFLIGHT --repo "$repo" --body on >/dev/null || stop "GitHub did not turn it on"
  # A .p12 brings its own key. The one that is here then waits for another certificate.
  [ -z "$certificate" ] || forget_request

  echo "ok GitHub has it all, for main alone. To send the first build:"
  echo "   gh workflow run testflight.yml --repo $repo --ref main -f app=ios"
  echo "Now delete the files in $folder. If one is ever needed again, Apple makes another."
}

finish_mac() {
  local folder="$1" lab file subject profile names name
  [ -d "$folder" ] || stop "there is no folder $folder"
  profile="$(one "$folder" '*.provisionprofile')"
  [ -n "$profile" ] || stop "$folder has no profile (.provisionprofile)"
  [ -f "$kept/key.pem" ] || stop "the key of these certificates is not on this computer. It is where 'begin' ran"
  open_lab
  cp "$kept/key.pem" "$lab/key.pem"
  for file in "$folder"/*.cer; do
    [ -f "$file" ] || continue
    openssl x509 -inform DER -in "$file" -out "$lab/one.pem" 2>/dev/null || stop "$(basename "$file") is not a certificate"
    subject="$(openssl x509 -in "$lab/one.pem" -noout -subject)"
    case "$subject" in
      *"3rd Party Mac Developer Application"*) name=application ;;
      *"3rd Party Mac Developer Installer"*) name=installer ;;
      *) stop "$(basename "$file") is of another kind. It has to be Mac App Distribution or Mac Installer Distribution" ;;
    esac
    [ ! -e "$lab/$name.pem" ] || stop "$folder has more than one certificate of the $name. Leave there only those of FoldBots"
    ours "$lab/one.pem" || stop "$(basename "$file") is of another request. Make it from the file that 'begin' gave"
    in_time "$lab/one.pem" || stop "$(basename "$file") has expired"
    mv "$lab/one.pem" "$lab/$name.pem"
  done
  [ -e "$lab/application.pem" ] || stop "$folder has no certificate of the kind Mac App Distribution (.cer)"
  [ -e "$lab/installer.pem" ] || stop "$folder has no certificate of the kind Mac Installer Distribution (.cer)"
  profile_is_of mac "$profile" "$lab/application.pem"

  gh_of_the_owner
  [ "$(branches_allowed)" = "branch main" ] ||
    stop "the environment testflight is missing, or open to more than main. Nothing was sent. 'finish' makes it, for the iOS app"
  names="$(gh secret list --repo "$repo" --env testflight --json name --jq '.[].name')"
  for name in ASC_KEY_ID ASC_KEY_P8; do
    grep -qx "$name" <<<"$names" || stop "GitHub has no $name yet. Set up the iOS app first: its key sends the Mac app too"
  done
  # One file for both: they are of one key, and a keychain does not take the same key two times.
  put_signing MAC "$profile" "$lab/application.pem" "$lab/installer.pem"
  names="$(gh secret list --repo "$repo" --env testflight --json name --jq '.[].name')"
  for name in MAC_CERTIFICATE_P12 MAC_CERTIFICATE_PASSWORD MAC_PROFILE; do
    grep -qx "$name" <<<"$names" || stop "GitHub does not show $name. The key is still on this computer: run this again"
  done
  gh variable set TESTFLIGHT_MAC --repo "$repo" --body on >/dev/null || stop "GitHub did not turn it on"
  forget_request

  echo "ok GitHub has it all, for main alone. To send the first build:"
  echo "   gh workflow run testflight.yml --repo $repo --ref main -f app=mac"
  echo "Now delete the files in $folder. If one is ever needed again, Apple makes another."
}

case "${1-}:$#" in
  begin:1) begin ;;
  finish:2) finish "$2" ;;
  finish-mac:2) finish_mac "$2" ;;
  *) stop "usage: scripts/testflight-setup.sh begin, and then: finish <folder>, or finish-mac <folder>" ;;
esac

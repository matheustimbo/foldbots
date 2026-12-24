#!/usr/bin/env bash
# The whole loop on a desktop, with the safe place this computer has: a device comes in by a link, opens again without
# one, is removed by another device, says so at its next start, and has nothing left after.
#
#   tool/pair_loop.sh <program>     a debug or profile build of test/demo/pair_loop.dart: a release keeps under the real name
#
# On Linux with no session of its own: dbus-run-session, an unlocked keyring and Xvfb, as tool/keyring.sh does for the store.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/flutter.sh
program="$1"
said="$(mktemp)"
dart run test/pair_service.dart >"$said" &
service=$!
trap 'kill "$service" 2>/dev/null || true; rm -f "$said"' EXIT
for _ in $(seq 60); do grep -q PAIR "$said" && break; sleep 0.5; done
link="$(sed -n 's/^PAIR //p' "$said")"
[ -n "$link" ] || { echo "FAIL the stand-in service did not start" >&2; exit 1; }

# What the app says, held to a sentence of the page it has to be on.
opens() {
  local what="$1" wants="$2" page
  # The program ends by itself. One that does not, as a build of another target, is ended after 40 seconds.
  page="$(perl -e 'alarm 40; exec @ARGV' "$program" 2>&1 | grep '^.*LOOP ' || true)"
  if ! grep -qF "$wants" <<<"$page"; then
    echo "FAIL $what: wanted \"$wants\", got: ${page:-nothing}" >&2
    exit 1
  fi
  echo "ok $what"
}

FOLDBOTS_LOOP_LINK="$link" opens "comes in by a typed link" "bot-coral"
opens "is in at the next start, with no link" "bot-coral"
curl -fsS "${link%%/pair*}/lab/remove"
opens "learns at the next start that it was removed" "Este aparelho foi removido."
opens "has nothing left after" "Este aparelho ainda não entrou."

#!/usr/bin/env bash
# The cases of scripts/ci-areas.sh.
set -euo pipefail
cd "$(dirname "$0")"

failed=0
# $1: the areas that are to run. The rest: the changed paths.
expect() {
  local want="$1" got
  shift
  got="$(printf '%s\n' "$@" | ./ci-areas.sh | sed -n 's/=true$//p' | tr '\n' ' ')"
  [ "${got% }" = "$want" ] || { echo "FAIL $*: ran '${got% }', not '${want}'" >&2; failed=1; }
}

expect "rust web client app" crates/central/src/lib.rs
expect "web app" apps/web/src/i18n/pt.json
expect "web app" design/tokens.json
expect "web app" packages/foldies/data/geometry.json
expect "client app" packages/foldbots_client/lib/foldbots_client.dart
expect "client app" apps/app/tool/chrome.dart
expect "app" packages/foldies_flutter/lib/foldies_flutter.dart
expect "app" apps/app/lib/main.dart docs/flutter-app.md
expect "" README.md AGENTS.md
expect "rust web client app" apps/app/lib/main.dart crates/jail/src/lib.rs
# What reaches everything: what builds and runs the rest, what tests read, and what nobody named.
for path in Cargo.lock mise.toml pnpm-lock.yaml .github/workflows/ci.yml scripts/node.sh docs/install.md \
  packages/client-contract-dart/lib/a.dart packages/foldies-new/a.ts apps/new/a .fvmrc a; do
  expect "rust web client app" "$path"
done
expect "rust web client app" ""
[ "$failed" = 0 ] && echo "ci-areas: every case holds"
exit "$failed"

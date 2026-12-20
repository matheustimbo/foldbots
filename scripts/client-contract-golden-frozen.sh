#!/usr/bin/env bash
# Fails when HEAD changes, adds, or deletes a file under a golden/v<N>/ that is published.
#
# A version is published when its directory exists on the base branch: from then on older
# clients and servers may send exactly those bytes. The check compares HEAD with its merge base
# with the base branch, so a version the base gained after this branch started does not count as
# changed here. A new golden/v<N+1>/ passes, and so does anything outside golden/.
#
#   scripts/client-contract-golden-frozen.sh <base-ref>     e.g. origin/main
set -euo pipefail

base=${1:?usage: scripts/client-contract-golden-frozen.sh <base-ref>}
cd "$(dirname "$0")/.."
golden=crates/client-contract/golden

since="$(git merge-base "$base" HEAD)"
published=()
if git cat-file -e "$base:$golden" 2>/dev/null; then
  mapfile -t published < <(git ls-tree -d --name-only "$base:$golden")
fi
if [ ${#published[@]} -eq 0 ]; then
  echo "ok: $base publishes no golden set yet"
  exit 0
fi

changed="$(git diff --name-status "$since" HEAD -- "${published[@]/#/$golden/}")"
if [ -n "$changed" ]; then
  echo "FAIL: this branch changes a golden set that $base already publishes:" >&2
  echo "$changed" >&2
  echo "Published fixtures never change. Make the change additive and record it as a new version (see crates/client-contract/README.md)." >&2
  exit 1
fi
echo "ok: ${published[*]} unchanged since $base"

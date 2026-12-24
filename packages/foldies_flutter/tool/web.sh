#!/usr/bin/env bash
# The gallery in Chrome: see README.md. Usage: tool/web.sh <out dir>, with FOLDIES_CHROMIUM set.
set -euo pipefail
out=${1:?usage: tool/web.sh <out dir>}
: "${FOLDIES_CHROMIUM:?Set FOLDIES_CHROMIUM to a Chromium or Chrome binary, for example /usr/bin/chromium}"
cd "$(dirname "$0")/.."
pnpm install --frozen-lockfile --filter @foldbots/foldies
(cd example && flutter build web --wasm --profile --no-web-resources-cdn)
node tool/compare.mjs "$out"
node perf/measure.mjs web chrome-wasm

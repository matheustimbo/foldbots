#!/usr/bin/env bash
# The web build of the Flutter app, as it is served, and its budget (perf/web.json).
# Nothing of it comes from another host: the engine and the fonts are in the build.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/flutter.sh
command -v node >/dev/null || { echo "this needs node. Run it with: mise run app-web" >&2; exit 1; }

export FLUTTER_SUPPRESS_ANALYTICS=true
flutter build web --release --wasm --no-web-resources-cdn --enable-wasm-deferred-loading
# For a debugger, and asked for by no browser: 8 MB of each version.
find build/web -type f \( -name '*.symbols' -o -name '*.map' \) -delete
node tool/fallback_fonts.mjs
node tool/compress.mjs
dart run tool/web_budget.dart

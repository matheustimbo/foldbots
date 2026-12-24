#!/usr/bin/env bash
# The web build of the Flutter app, as it is served, and its budget (perf/web.json).
# Nothing of it comes from another host: the engine and the fonts are in the build.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/flutter.sh

flutter build web --release --wasm --no-web-resources-cdn --enable-wasm-deferred-loading
dart run tool/web_budget.dart

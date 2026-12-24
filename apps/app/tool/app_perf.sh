#!/usr/bin/env bash
# The frames and the start of the list with 500 conversations in Chrome, held to perf/frames.json.
# The numbers are of the computer it runs on, so it is run by hand, with nothing heavy beside it.
set -euo pipefail
cd "$(dirname "$0")/.."
source tool/flutter.sh

build=$(mktemp -d)
trap 'rm -rf "$build"' EXIT
flutter build web --release --wasm --no-web-resources-cdn --enable-wasm-deferred-loading \
  -t test/demo/measure.dart --output "$build"
dart run tool/perf.dart web "$build"

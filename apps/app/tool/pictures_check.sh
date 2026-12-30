#!/usr/bin/env bash
# Runs Pictures.swift on a Mac, as it is: what leaves the device of a photo says nothing of where it was taken, nor
# anything else that its file says. pictures_check.swift has the cases. It needs swiftc, and neither Flutter nor Xcode's
# project: the few names that the code takes from Flutter are in pictures_flutter.swift.
set -euo pipefail
cd "$(dirname "$0")/.."
[ "$(uname)" = Darwin ] || { echo "FAIL it reads photos with what only a Mac has. CI runs it (.github/workflows/apple.yml)" >&2; exit 1; }
made="$(mktemp -d)"
trap 'rm -rf "$made"' EXIT
swiftc -parse-as-library -emit-library -static -emit-module -module-name FlutterMacOS \
  -emit-module-path "$made/FlutterMacOS.swiftmodule" -o "$made/libFlutterMacOS.a" tool/pictures_flutter.swift
# In one file, so that the cases see what is private there.
{
  echo '#sourceLocation(file: "Pictures.swift", line: 1)'
  cat Pictures.swift
  echo '#sourceLocation(file: "pictures_check.swift", line: 1)'
  cat tool/pictures_check.swift
} >"$made/main.swift"
swiftc -I "$made" -L "$made" -lFlutterMacOS -o "$made/check" "$made/main.swift"
"$made/check" test/platform/photos "$made"

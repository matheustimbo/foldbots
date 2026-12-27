#!/usr/bin/env bash
# Puts the Flutter that .fvmrc pins first in PATH, for the scripts beside this one, or fails with what to
# do. It looks at FOLDBOTS_FLUTTER (the folder of an SDK), at PATH, and where fvm keeps its SDKs. Any other
# version is refused: a build of another Flutter has other sizes, other lints and another renderer.
pinned="$(sed -n 's/.*"flutter": *"\([^"]*\)".*/\1/p' "$(dirname "${BASH_SOURCE[0]}")/../../../.fvmrc")"

version_of() { sed -n 's/.*"frameworkVersion": *"\([^"]*\)".*/\1/p' "$1/bin/cache/flutter.version.json" 2>/dev/null || true; }

find_flutter() {
  local in_path sdk
  in_path="$(command -v flutter || true)"
  [ -z "$in_path" ] || in_path="$(cd "$(dirname "$(readlink -f "$in_path")")/.." && pwd)"
  # Flutter deletes the file with its version when it sets itself up, and writes it at the end. One that was cut in
  # between, by a power cut or a lost network, does it again here: mise takes it for installed.
  if [ -x "${in_path:-/nowhere}/bin/flutter" ] && [ ! -e "$in_path/bin/cache/flutter.version.json" ]; then
    "$in_path/bin/flutter" --version >&2 || echo "Flutter in $in_path could not set itself up. The reason is above." >&2
  fi
  for sdk in "${FOLDBOTS_FLUTTER:-}" "$in_path" "${FVM_CACHE_PATH:-$HOME/fvm}/versions/$pinned"; do
    if [ -n "$sdk" ] && [ "$(version_of "$sdk")" = "$pinned" ]; then
      echo "$sdk"
      return
    fi
  done
  echo "FAIL Flutter $pinned is needed (.fvmrc) and was not found." >&2
  echo "     Install it with: fvm install $pinned" >&2
  echo "     or name the folder of one: FOLDBOTS_FLUTTER=/path/to/flutter. A new SDK needs one run of its own 'flutter --version' first." >&2
  exit 1
}

flutter_sdk="$(find_flutter)"
export PATH="$flutter_sdk/bin:$PATH" FOLDBOTS_FLUTTER="$flutter_sdk"
echo "== flutter $pinned"

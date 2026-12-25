#!/usr/bin/env bash
# The tests of one crate, its test programs at once. `cargo test` runs them one after the other, and those
# of crates/central mostly wait: for a process, a file, a bound of time. It is for the loop of a change, on
# any system: what must pass before a push is the crate's own task (see AGENTS.md), which also runs the
# ignored tests and looks for what they left.
#
#   scripts/test-at-once.sh central                    every test program, and the examples in the docs
#   scripts/test-at-once.sh central door hostile       tests/door.rs and tests/hostile.rs
#
# FOLDBOTS_AT_ONCE says how many run at a time, 4 unless it is set.
set -euo pipefail
cd "$(dirname "$0")/.."
# shellcheck source=scripts/at-once.sh
source scripts/at-once.sh

crate="${1:?"which crate? scripts/test-at-once.sh <crate> [test program ...]"}"
shift
only=()
for name in "$@"; do only+=(--test "$name"); done

# A line for each program: "  Executable tests/door.rs (target/debug/...)".
built="$(cargo test --color never -p "$crate" ${only[@]+"${only[@]}"} --no-run 2>&1)" || {
  printf '%s\n' "$built" >&2
  exit 1
}
programs="$(sed -n 's/^ *Executable \(.*\) (\(.*\))$/\2 \1/p' <<<"$built")"
[ -n "$programs" ] || {
  echo "FAIL cargo named no test program of $crate" >&2
  exit 1
}

root="$PWD"
# As cargo runs one: in the crate's folder.
program() {
  cd "$root/crates/$crate"
  CARGO_MANIFEST_DIR="$PWD" "$1"
}
while read -r file name; do
  # Whole where CARGO_TARGET_DIR is, else from here.
  [ "${file#/}" != "$file" ] || file="$root/$file"
  at_once "$name" program "$file"
done <<<"$programs"
[ "$#" -gt 0 ] || at_once "examples in the docs" cargo test -q -p "$crate" --doc
all_ended

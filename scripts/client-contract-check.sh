#!/usr/bin/env bash
# The client contract's checks, beyond the Rust gate in `mise run check`:
#   1. the generator's own tests
#   2. the committed generated files are what the generator writes now. The check generates
#      into a temporary directory and never writes to the working tree
#   3. type-level checks: mixed-up ids are refused, and exhaustive matches stop compiling when
#      a kind is added, in Rust, TypeScript, and Dart
#   4. round trip and compatibility: TypeScript and Dart decode and re-encode every recorded
#      fixture of every version, and Rust compares the result with its own. Every language must
#      refuse every input in the must-reject corpus, and take exactly the frames of the
#      differential set that the scan's rule takes. TypeScript and Dart replay every recorded
#      sequence and reach the state it expects, and agree with Rust on every case of cases.json:
#      the texts that are blank and the close reasons
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

crate=crates/client-contract
ts=packages/client-contract-ts
dart_pkg=packages/client-contract-dart

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

started=$SECONDS
step() { echo "== $* (at ${SECONDS}s)"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

# Runs a command in a directory, without building a shell string from the path.
in_dir() { # <dir> <command>...
  (cd "$1" && shift && "$@")
}

# Expects a command to fail with a given message in its output, at least once, or exactly
# <count> times when a count is given.
expect_failure() { # <label> <pattern> [--count <n>] <command>...
  local label=$1 pattern=$2 count=""; shift 2
  if [ "$1" = --count ]; then count=$2; shift 2; fi
  local out found
  if out="$("$@" 2>&1)"; then fail "$label: it compiled, and it must not"; fi
  found="$(grep -cE -- "$pattern" <<<"$out" || true)"
  if [ "$found" = 0 ] || { [ -n "$count" ] && [ "$found" != "$count" ]; }; then
    echo "$out" >&2
    fail "$label: expected ${count:-some} /$pattern/, found $found"
  fi
  echo "   ok: $label"
}

echo "== tools: node $(node --version), tsc $(tsc --version), $(dart --version 2>&1)"

step "1/4 generator tests"
node --test "$crate/codegen/"

step "2/4 the committed generated files are up to date"
regenerate="Run \`mise run client-contract-gen\` and commit the result."
cargo test --quiet -p client-contract --bin client-contract -- --exact \
  tests::schema_json_is_up_to_date tests::the_current_version_is_recorded_as_the_contract_writes_it \
  tests::the_sequences_are_up_to_date \
  || fail "schema.json, the current golden set, or sequences/ is stale. $regenerate"
fresh="$work/fresh"
mkdir -p "$fresh"
cp -R "$ts" "$fresh/ts"
cp -R "$dart_pkg" "$fresh/dart"
node "$crate/codegen/schema2code.mjs" "$crate/schema.json" \
  --ts "$fresh/ts/src/index.ts" --dart "$fresh/dart/lib/foldbots_client_contract.dart"
dart format --output=write "$fresh/dart/lib/foldbots_client_contract.dart" > /dev/null
stale=0
diff -u "$ts/src/index.ts" "$fresh/ts/src/index.ts" >&2 || stale=1
diff -u "$dart_pkg/lib/foldbots_client_contract.dart" "$fresh/dart/lib/foldbots_client_contract.dart" >&2 || stale=1
[ "$stale" = 0 ] || fail "the generated TypeScript or Dart is stale. $regenerate"
echo "   ok: nothing is stale"

step "3/4 type-level checks"
(cd "$dart_pkg" && dart pub get --offline > /dev/null)
(cd "$ts" && tsc -p .) || fail "TypeScript does not type-check (a @ts-expect-error on mixed-up ids compiles, or worse)"
echo "   ok: TypeScript type-checks, and its @ts-expect-error lines on mixed-up ids hold"
(cd "$dart_pkg" && dart analyze --fatal-infos > /dev/null) || fail "Dart does not analyze clean"
echo "   ok: Dart analyzes clean"
mixed_ids="$dart_pkg/tool/must_not_compile/mixed_ids.dart"
expect_failure "Dart refuses each mixed-up id" "argument_type_not_assignable" \
  --count "$(grep -c '// error: argument_type_not_assignable' "$mixed_ids")" dart analyze "$mixed_ids"
expect_failure "Rust refuses mixed-up ids" "error\[E0308\]" \
  cargo rustc --quiet -p client-contract --bin client-contract -- --cfg 'misuse="mixed_ids"'
expect_failure "Rust refuses a match that misses a kind" "error\[E0004\]" \
  cargo rustc --quiet -p client-contract --bin client-contract -- --cfg 'misuse="missing_arm"'
for addition in event-kind enum-value; do
  grown="$work/$addition"
  mkdir -p "$grown"
  cp -R "$ts" "$grown/ts"
  cp -R "$dart_pkg" "$grown/dart"
  node scripts/client-contract-grow-schema.mjs "$crate/schema.json" "$grown/schema.json" "$addition"
  node "$crate/codegen/schema2code.mjs" "$grown/schema.json" \
    --ts "$grown/ts/src/index.ts" --dart "$grown/dart/lib/foldbots_client_contract.dart"
  expect_failure "TypeScript stops compiling when the contract gains an $addition" \
    "check/describe.ts.*not assignable to parameter of type 'never'" in_dir "$grown/ts" tsc -p .
  expect_failure "Dart stops compiling when the contract gains an $addition" \
    "tool/describe.dart.*non_exhaustive_switch" in_dir "$grown/dart" dart analyze
done

step "4/4 round trip and compatibility of every recorded version, the must-reject corpus, the differential set, the sequences, and the cases"
node "$ts/check/roundtrip.mjs" "$crate/golden" "$crate/must-reject" "$work/out/ts"
(cd "$dart_pkg" && dart run tool/roundtrip.dart "$root/$crate/golden" "$root/$crate/must-reject" "$work/out/dart")
cargo run --quiet -p client-contract -- verify --client "ts=$work/out/ts" --client "dart=$work/out/dart"
node scripts/client-contract-differential.mjs "$work/differential.json"
node "$ts/check/differential.mjs" "$work/differential.json" "$work/out/ts-differential.json"
(cd "$dart_pkg" && dart run tool/differential.dart "$work/differential.json" "$work/out/dart-differential.json")
cargo run --quiet -p client-contract -- differential "$work/differential.json" \
  --client "ts=$work/out/ts-differential.json" --client "dart=$work/out/dart-differential.json"
node "$ts/check/replay.mjs" "$crate/sequences"
(cd "$dart_pkg" && dart run tool/replay.dart "$root/$crate/sequences")
node "$ts/check/cases.mjs" "$crate/cases.json"
(cd "$dart_pkg" && dart run tool/cases.dart "$root/$crate/cases.json")

echo "== client contract: every check passed in $((SECONDS - started))s"

#!/usr/bin/env bash
# The client contract's checks, beyond the Rust gate in `mise run check`:
#   1. the generator's own tests
#   2. regenerating everything leaves the working tree unchanged
#   3. type-level checks: mixed-up ids are refused, and exhaustive matches stop compiling when
#      a kind is added, in Rust, TypeScript, and Dart
#   4. round trip and compatibility: TypeScript and Dart decode and re-encode every recorded
#      fixture of every version, and Rust compares the result with its own. Every language must
#      refuse every input in the must-reject corpus
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

crate=crates/client-contract
ts=packages/client-contract-ts
dart_pkg=packages/client-contract-dart
generated=("$crate/schema.json" "$crate/golden" "$ts/src" "$dart_pkg/lib")

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

started=$SECONDS
step() { echo "== $* (at ${SECONDS}s)"; }
fail() { echo "FAIL: $*" >&2; exit 1; }

# Expects a command to fail with a given message in its output.
expect_failure() { # <label> <pattern> <command>...
  local label=$1 pattern=$2; shift 2
  local out
  if out="$("$@" 2>&1)"; then fail "$label: it compiled, and it must not"; fi
  grep -qE -- "$pattern" <<<"$out" || { echo "$out" >&2; fail "$label: failed, but not with /$pattern/"; }
  echo "   ok: $label"
}

step "1/4 generator tests"
node --test "$crate/codegen/"

step "2/4 regenerating leaves the working tree unchanged"
snapshot() { find "${generated[@]}" -type f -print0 | sort -z | xargs -0 sha256sum; }
before="$(snapshot)"
scripts/client-contract-gen.sh
if [ "$(snapshot)" != "$before" ]; then
  git status --short -- "${generated[@]}" >&2
  fail "generated files were stale. They are regenerated now: review and commit them."
fi
echo "   ok: nothing changed"

step "3/4 type-level checks"
(cd "$dart_pkg" && dart pub get --offline > /dev/null)
(cd "$ts" && tsc -p .) || fail "TypeScript does not type-check (a @ts-expect-error on mixed-up ids compiles, or worse)"
echo "   ok: TypeScript type-checks, and its @ts-expect-error lines on mixed-up ids hold"
(cd "$dart_pkg" && dart analyze --fatal-infos > /dev/null) || fail "Dart does not analyze clean"
echo "   ok: Dart analyzes clean"
expect_failure "Dart refuses mixed-up ids" "argument_type_not_assignable" \
  dart analyze "$dart_pkg/tool/must_not_compile/mixed_ids.dart"
expect_failure "Rust refuses mixed-up ids" "error\[E0308\]" \
  cargo rustc --quiet -p client-contract --bin client-contract -- --cfg 'misuse="mixed_ids"'
expect_failure "Rust refuses a match that misses a kind" "error\[E0004\]" \
  cargo rustc --quiet -p client-contract --bin client-contract -- --cfg 'misuse="missing_arm"'
for addition in event-kind enum-value; do
  grown="$work/$addition"
  mkdir -p "$grown"
  cp -r "$ts" "$grown/ts"
  cp -r "$dart_pkg" "$grown/dart"
  node scripts/client-contract-grow-schema.mjs "$crate/schema.json" "$grown/schema.json" "$addition"
  node "$crate/codegen/schema2code.mjs" "$grown/schema.json" \
    --ts "$grown/ts/src/index.ts" --dart "$grown/dart/lib/t3_bots_client_contract.dart"
  expect_failure "TypeScript stops compiling when the contract gains an $addition" \
    "check/describe.ts.*not assignable to parameter of type 'never'" bash -c "cd '$grown/ts' && tsc -p ."
  expect_failure "Dart stops compiling when the contract gains an $addition" \
    "tool/describe.dart.*non_exhaustive_switch" bash -c "cd '$grown/dart' && dart analyze"
done

step "4/4 round trip and compatibility of every recorded version, and the must-reject corpus"
node "$ts/check/roundtrip.mjs" "$crate/golden" "$crate/must-reject" "$work/out/ts"
(cd "$dart_pkg" && dart run tool/roundtrip.dart "$root/$crate/golden" "$root/$crate/must-reject" "$work/out/dart")
cargo run --quiet -p client-contract -- verify --client "ts=$work/out/ts" --client "dart=$work/out/dart"

echo "== client contract: every check passed in $((SECONDS - started))s"

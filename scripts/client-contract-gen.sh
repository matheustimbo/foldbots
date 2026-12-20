#!/usr/bin/env bash
# Regenerates the client contract's committed artifacts from the Rust types:
# schema.json, the fixtures of the current version, and the TypeScript and Dart packages.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

crate=crates/client-contract
ts=packages/client-contract-ts/src/index.ts
dart_out=packages/client-contract-dart/lib/foldbots_client_contract.dart

cargo run --quiet -p client-contract -- write
node "$crate/codegen/schema2code.mjs" "$crate/schema.json" --ts "$ts" --dart "$dart_out"
dart format --output=write "$dart_out" > /dev/null

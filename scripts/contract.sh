#!/usr/bin/env bash
# Runs the adapter's contract tests against real T3 Code servers.
# T3_BINS is a comma-separated list of label=path. By default it is the pinned stable
# binary from .cache/ and the `t3` found in PATH.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"

if [ -z "${T3_BINS:-}" ]; then
  stable="$(scripts/fetch-t3.sh)"
  T3_BINS="stable=${stable}"
  if installed="$(command -v t3)"; then
    T3_BINS="${T3_BINS},installed=${installed}"
  else
    echo "no \`t3\` in PATH. Running against the stable binary only." >&2
  fi
fi
export T3_BINS

exec cargo test -p t3-adapter --test contract -- --ignored --test-threads=1 "$@"

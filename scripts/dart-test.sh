#!/usr/bin/env bash
# Bound the number of test engines on shared hosts. Explicit runner flags take precedence.
set -euo pipefail
runner="$1"
shift
for arg in "$@"; do
  case "$arg" in
    --) break ;;
    --concurrency|--concurrency=*|-j|-j[0-9]*) exec "$runner" test "$@" ;;
  esac
done

if [[ -n ${FOLDBOTS_TEST_CONCURRENCY+x} ]]; then
  jobs="$FOLDBOTS_TEST_CONCURRENCY"
  if ! [[ "$jobs" =~ ^[1-9][0-9]*$ ]]; then
    echo "FOLDBOTS_TEST_CONCURRENCY must be a positive integer" >&2
    exit 1
  fi
else
  cpus="$(nproc 2>/dev/null || sysctl -n hw.ncpu 2>/dev/null || echo 4)"
  jobs=$((cpus / 2))
  if (( jobs < 1 )); then jobs=1; fi
  if (( jobs > 4 )); then jobs=4; fi
fi
exec "$runner" test --concurrency="$jobs" "$@"

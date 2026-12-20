#!/usr/bin/env bash
# Runs the adapter's contract tests against real T3 Code servers.
# T3_BINS is a comma-separated list of label=path. By default it is the pinned stable
# binary from .cache/ and the `t3` found in PATH.
# Every lab lives under one fresh directory. After the run the script fails if any process still
# names that directory, if anything is mounted under it, or if anything is left in it.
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

# Short and outside any profile: the AppImage mounts itself under the lab's TMPDIR.
T3_LAB_ROOT="$(mktemp -d /tmp/t3-bots-lab.XXXXXX)"
export T3_LAB_ROOT

leftovers() {
  local found=0 pid cmd
  for dir in /proc/[0-9]*; do
    pid="${dir#/proc/}"
    [ "$pid" = "$$" ] && continue
    if grep -qaF "${T3_LAB_ROOT}/" "$dir/cmdline" "$dir/environ" 2>/dev/null; then
      cmd="$(tr '\0' ' ' <"$dir/cmdline" 2>/dev/null | cut -c1-160)"
      echo "leftover process ${pid}: ${cmd}" >&2
      found=1
    fi
  done
  if awk -v root="${T3_LAB_ROOT}/" 'index($2, root) == 1 { print "leftover mount " $2; bad = 1 } END { exit !bad }' /proc/mounts >&2; then
    found=1
  fi
  if [ -n "$(ls -A "$T3_LAB_ROOT")" ]; then
    echo "leftover files in ${T3_LAB_ROOT}:" >&2
    ls -A "$T3_LAB_ROOT" >&2
    found=1
  fi
  return "$found"
}

status=0
summary=()
IFS=',' read -r -a entries <<<"$T3_BINS"
for entry in "${entries[@]}"; do
  [ -n "$entry" ] || continue
  label="${entry%%=*}"
  echo "=== contract tests against ${label}: ${entry#*=}"
  bin_status=0
  T3_BINS="$entry" cargo test -p t3-adapter --test contract -- --ignored --test-threads=1 "$@" || bin_status=$?
  if [ "$bin_status" -eq 0 ]; then summary+=("${label}: passed"); else summary+=("${label}: FAILED"); status=1; fi
done
echo "=== summary"
printf '%s\n' "${summary[@]}"

if leftovers; then
  echo "contract run left nothing behind (${T3_LAB_ROOT})"
else
  echo "contract run left something behind" >&2
  status=1
fi
rmdir "$T3_LAB_ROOT" 2>/dev/null || true
exit "$status"

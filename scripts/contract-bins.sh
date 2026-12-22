#!/usr/bin/env bash
# Prints the binaries scripts/contract.sh tests, as label=path with a comma between.
# T3_BINS, when set, is the list as it is. Without it the list is the pinned stable binary alone:
# the `t3` in PATH is the owner's own, and it runs only when FOLDBOTS_CONTRACT_INSTALLED=1 asks.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"

if [ -n "${T3_BINS:-}" ]; then
  echo "$T3_BINS"
  exit
fi
installed=
if [ "${FOLDBOTS_CONTRACT_INSTALLED:-}" = 1 ]; then
  installed="$(command -v t3)" || {
    echo "FOLDBOTS_CONTRACT_INSTALLED=1 asks for the installed \`t3\`, and PATH has none. Install it, or unset the variable." >&2
    exit 1
  }
fi
stable="$("$here/fetch-t3.sh")"
echo "stable=${stable}${installed:+,installed=${installed}}"

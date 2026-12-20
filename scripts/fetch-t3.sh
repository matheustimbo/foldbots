#!/usr/bin/env bash
# Downloads the pinned stable T3 Code for Linux x64 into .cache/t3/<version>/ and verifies its SHA-256.
# The contract tests use this binary next to the `t3` installed on the machine.
set -euo pipefail

version="0.1.17"
sha256="bf4f5fb427ccc44d980f67884252febc8f34f5902ac07734c1cac2b2b33f332e"
asset="t3-${version}-linux-x64.tar.gz"
url="https://github.com/pingdotgg/t3code/releases/download/v${version}/${asset}"

root="$(cd "$(dirname "$0")/.." && pwd)"
dest="${root}/.cache/t3/${version}"
bin="${dest}/t3-${version}-linux-x64/t3"

if [ -x "$bin" ]; then
  echo "$bin"
  exit 0
fi

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) ;;
  *) echo "fetch-t3.sh only knows the Linux x64 package. Set T3_BINS by hand on this machine." >&2; exit 1 ;;
esac

mkdir -p "$dest"
tmp="$(mktemp "${dest}/download.XXXXXX")"
trap 'rm -f "$tmp"' EXIT
curl --fail --location --silent --show-error --output "$tmp" "$url"
echo "${sha256}  ${tmp}" | sha256sum --check --quiet
tar -xzf "$tmp" -C "$dest"
[ -x "$bin" ] || { echo "the package did not contain $bin" >&2; exit 1; }
echo "$bin"

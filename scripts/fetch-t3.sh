#!/usr/bin/env bash
# Downloads the pinned stable T3 Code for Linux x64 into .cache/t3/<version>/ and verifies its SHA-256.
# The contract tests use this binary next to the `t3` installed on the machine.
# The verified package stays in .cache/t3/downloads/. CI caches that directory alone, and every
# extraction checks the package first, because a cache is not a trusted source. A tree that is
# already extracted is used as it is: this script only ever puts one there whole, moved into
# place after the package was verified. One run at a time works on the cache.
set -euo pipefail

version="0.1.17"
sha256="bf4f5fb427ccc44d980f67884252febc8f34f5902ac07734c1cac2b2b33f332e"
asset="t3-${version}-linux-x64.tar.gz"
url="https://github.com/pingdotgg/t3code/releases/download/v${version}/${asset}"

root="$(cd "$(dirname "$0")/.." && pwd)"
dest="${root}/.cache/t3/${version}"
bin="${dest}/t3-${version}-linux-x64/t3"
package="${root}/.cache/t3/downloads/${asset}"

cache="${root}/.cache/t3"
downloads="${cache}/downloads"
tree="${dest}/t3-${version}-linux-x64"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) ;;
  *) echo "fetch-t3.sh only knows the Linux x64 package. Set T3_BINS by hand on this machine." >&2; exit 1 ;;
esac

verified() {
  echo "${sha256}  $1" | sha256sum --check --status
}

command -v flock >/dev/null || { echo "fetch-t3.sh needs flock. On Debian or Ubuntu: apt-get install util-linux" >&2; exit 1; }

# A restored cache can hold anything. Whatever sits where a plain directory or a plain file
# belongs is removed, so nothing is written through a link. The lock is on the cache directory
# itself, so there is no lock file to be a link.
if [ -L "$cache" ] || { [ -e "$cache" ] && [ ! -d "$cache" ]; }; then
  rm -rf -- "$cache"
fi
mkdir -p "$cache"
exec 9<"$cache"
flock 9

if [ -x "$bin" ]; then
  echo "$bin"
  exit 0
fi

if [ -L "$downloads" ] || { [ -e "$downloads" ] && [ ! -d "$downloads" ]; }; then
  echo "discarding ${downloads}: it is not a plain directory." >&2
  rm -rf -- "$downloads"
fi
if [ -L "$dest" ] || { [ -e "$dest" ] && [ ! -d "$dest" ]; }; then
  rm -rf -- "$dest"
fi
mkdir -p "$dest" "$downloads"
# What a run that was killed left behind. No other run holds the lock, so none of it is in use.
rm -rf -- "$package".?????? "$dest"/extract.??????

if [ -L "$package" ] || { [ -e "$package" ] && [ ! -f "$package" ]; }; then
  echo "discarding ${package}: it is not a plain file." >&2
  rm -rf -- "$package"
elif [ -f "$package" ] && ! verified "$package"; then
  echo "discarding ${package}: its SHA-256 is not the pinned one. Downloading it again." >&2
  rm -f -- "$package"
fi

tmp=
staging=
trap 'rm -rf -- "$tmp" "$staging"' EXIT
if [ ! -f "$package" ]; then
  tmp="$(mktemp "${package}.XXXXXX")"
  curl --fail --location --silent --show-error --retry 6 --retry-all-errors --retry-max-time 180 --connect-timeout 20 --speed-limit 1024 --speed-time 60 --output "$tmp" "$url"
  verified "$tmp" || { echo "${url} does not match the pinned SHA-256 ${sha256}" >&2; exit 1; }
  mv -T -- "$tmp" "$package"
fi

# Extract beside the destination and move the tree in whole, so an interrupted run never leaves
# a half tree with an executable `t3` in it.
staging="$(mktemp -d "${dest}/extract.XXXXXX")"
tar -xzf "$package" -C "$staging"
[ -x "${staging}/t3-${version}-linux-x64/t3" ] || { echo "the package did not contain $bin" >&2; exit 1; }
rm -rf -- "$tree"
mv -T -- "${staging}/t3-${version}-linux-x64" "$tree"
echo "$bin"

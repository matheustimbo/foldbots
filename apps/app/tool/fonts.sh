#!/usr/bin/env bash
# Cuts the app's fonts out of the variable ones that Google Fonts publishes (all under the SIL Open Font License): the
# weights that design/tokens.json uses, with the Latin letters. The result is committed. Run it only to change a font.
# Needs curl, shasum and uvx.
set -euo pipefail
cd "$(dirname "$0")/.."

commit=ba5b6e57f9ba58c967fbe54dafb5eaa12fcc77c9
from="https://raw.githubusercontent.com/google/fonts/$commit/ofl"
# What Google calls latin and latin-ext, as the React app's packages have it.
latin=U+0020-007E,U+00A0-02FF,U+0304,U+0308,U+0329,U+1D00-1DBF,U+1E00-1E9F,U+1EF2-1EFF,U+2000-206F,U+20A0-20C0,U+2113,U+2122,U+2190-2193,U+2212,U+2215,U+2C60-2C7F,U+A720-A7FF,U+FEFF,U+FFFD
scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
tools=(uvx --quiet --from 'fonttools==4.60.1')

# get <path under ofl/> <name> <sha256>
get() {
  curl -fsSL -o "$scratch/$2" "$from/$1"
  echo "$3  $scratch/$2" | shasum -a 256 -c - >/dev/null
}
# cut <name> <out> <unicodes> <axis=value>...
cut_font() {
  local name="$1" out="$2" unicodes="$3"
  shift 3
  "${tools[@]}" fonttools varLib.instancer --quiet --static --update-name-table -o "$scratch/static-$out" "$scratch/$name" "$@" ||
    "${tools[@]}" fonttools varLib.instancer --quiet --static -o "$scratch/static-$out" "$scratch/$name" "$@"
  "${tools[@]}" pyftsubset "$scratch/static-$out" --unicodes="$unicodes" --layout-features='kern,liga,calt,ccmp,locl,mark,mkmk,tnum' --no-hinting --desubroutinize --output-file="assets/fonts/$out"
}

get 'figtree/Figtree%5Bwght%5D.ttf' figtree.ttf 26ad3db9b31ff7dde67a91ff515d022d2f495cd506590699cf264f0bfe6fb714
get 'bricolagegrotesque/BricolageGrotesque%5Bopsz,wdth,wght%5D.ttf' bricolage.ttf 413e7357809ddd12fd80a96a8a396de0e401638d4acd3cb3e37532f0472ac682
get 'geistmono/GeistMono%5Bwght%5D.ttf' geistmono.ttf d00e590b8eb3a59acc329b2d044fd143ae935090b7da33199ebee27cc7de8196

cut_font figtree.ttf figtree-400.ttf "$latin" wght=400
cut_font figtree.ttf figtree-600.ttf "$latin" wght=600
cut_font bricolage.ttf bricolage-grotesque-800.ttf "$latin" wght=800 wdth=100 opsz=14
# Code draws trees and tables with lines.
cut_font geistmono.ttf geist-mono-400.ttf "$latin,U+2500-259F" wght=400
ls -l assets/fonts

#!/usr/bin/env bash
# Regenerates the Unicode tables, crates/gitferry/src/fold/table.rs and
# crates/broker/src/git/masked.rs, from crates/gitferry/src/fold/table.py in a scratch copy, and
# fails when either differs from the one committed. Needs a python3 that embeds the tables'
# Unicode version (Python 3.14 embeds 16.0.0). Without one it says so and passes, unless
# FOLDBOTS_UNICODE_TABLES_REQUIRED is set and not empty, as CI sets it: then it fails.
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"
want=16.0.0
tables=(crates/gitferry/src/fold/table.rs crates/broker/src/git/masked.rs)

skip() {
  if [ -n "${FOLDBOTS_UNICODE_TABLES_REQUIRED:-}" ]; then
    echo "unicode-tables: $1" >&2
    exit 1
  fi
  echo "unicode-tables: SKIPPED, the tables were not checked: $1. Set FOLDBOTS_UNICODE_TABLES_REQUIRED=1 to fail instead." >&2
  exit 0
}

command -v python3 >/dev/null || skip "no python3 here; install Python 3.14, which embeds Unicode ${want}"
have="$(python3 -I -c 'import unicodedata; print(unicodedata.unidata_version)')"
[ "$have" = "$want" ] || skip "this python3 embeds Unicode ${have} and the tables are ${want}; run Python 3.14"

scratch="$(mktemp -d)"
trap 'rm -rf "$scratch"' EXIT
mkdir -p "$scratch/crates/gitferry/src/fold" "$scratch/crates/broker/src/git"
cp "$root/crates/gitferry/src/fold/table.py" "$scratch/crates/gitferry/src/fold/"
python3 -I "$scratch/crates/gitferry/src/fold/table.py"

# The first line names the Python that wrote the table: its patch version may differ.
same() { sed '1s/ (Python [^)]*)//' "$1"; }
status=0
for table in "${tables[@]}"; do
  if ! diff -u <(same "$root/$table") <(same "$scratch/$table") >&2; then
    echo "unicode-tables: ${table} is not what table.py writes: run python3 -I crates/gitferry/src/fold/table.py" >&2
    status=1
  fi
done
[ "$status" -eq 0 ] && echo "unicode-tables: ${tables[*]} are what table.py writes from Unicode ${have}"
exit "$status"

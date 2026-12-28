#!/usr/bin/env bash
# Prints the build number of a build that is signed now: the day and the time in UTC, as 20261228.1430. A build that is
# signed later has a higher one, also when a run is started again, and nothing has to be asked or kept. Apple compares
# the two parts as whole numbers, so the time has no zero ahead: 09:05 is 905.
# Usage: scripts/testflight-number.sh [YYYYMMDD.HHMM]
set -euo pipefail
now="${1:-$(date -u +%Y%m%d.%H%M)}"
[[ "$now" =~ ^[0-9]{8}\.[0-9]{4}$ ]] || { echo "FAIL not a time: $now" >&2; exit 1; }
echo "${now%.*}.$((10#${now#*.}))"

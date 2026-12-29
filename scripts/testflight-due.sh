#!/usr/bin/env bash
# Says whether a commit of main has something new for TestFlight. Usage: scripts/testflight-due.sh ios|mac <commit>, in a
# clone with its history. Each of the two apps has its own answer. Prints `due=true` or `due=false` for $GITHUB_OUTPUT, and the reason on standard error. What it cannot
# find out is an error, never an answer.
#
# It compares with the last commit that was really sent, and not with the one before: CI of main stops the run of a
# merge when the next one comes, and what that merge changed has to go with the next.
#
# BY_HAND=true: the owner asked for this build, so nothing new is needed.
# NEWEST_ONLY=true: main has to have no newer app than this commit. It is asked before a build, and not after it: where
# merges come one after the other, each would wait for the next. GITHUB_RUN_ATTEMPT from 2 on asks it too, for the run is
# an old one that somebody started again.
set -euo pipefail
cd "$(dirname "$0")/.."

stop() { echo "FAIL $1" >&2; exit 1; }

app="$1"
# The step of testflight.yml that sends each. A run may send one app and not the other.
case "$app" in
  ios) name="iOS app" step="Send to TestFlight" ;;
  mac) name="Mac app" step="Send the Mac app to TestFlight" ;;
  *) stop "the app is ios or mac" ;;
esac
commit="$(git rev-parse "$2^{commit}")"
repo="${GITHUB_REPOSITORY:-matheustimbo/foldbots}"

answer() {
  echo "$2" >&2
  echo "due=$1"
  exit 0
}

# Whether the app changed from one commit to the other.
changed() {
  local paths
  paths="$(git diff --no-renames --name-only "$1" "$2")"
  [ -n "$paths" ] || return 1
  paths="$(scripts/ci-areas.sh <<<"$paths")" || stop "scripts/ci-areas.sh failed"
  grep -qx "$app=true" <<<"$paths"
}

git fetch --quiet --no-tags origin refs/heads/main # and not a tag of that name
main="$(git rev-parse FETCH_HEAD)"
git merge-base --is-ancestor "$commit" "$main" || stop "$commit is not in main"

if { [ "${NEWEST_ONLY:-}" = true ] || [ "${GITHUB_RUN_ATTEMPT:-1}" -gt 1 ]; } && changed "$commit" "$main"; then
  answer false "main has a newer $name, which goes once CI passed on it. To send it now: Actions > TestFlight > Run workflow"
fi

# The name of each run ends in its commit (testflight.yml). Only a run whose step of sending passed has sent, in any
# attempt. A pull request, also one from a fork, cannot make a run of these two events.
last=
runs="$(gh api "repos/${repo}/actions/workflows/testflight.yml/runs?branch=main&per_page=100" \
  --jq '.workflow_runs[] | select(.event == "workflow_run" or .event == "workflow_dispatch") | "\(.id) \(.display_title | split(" ") | last)"')"
while read -r run sent; do
  [[ "$sent" =~ ^[0-9a-f]{40}$ ]] || continue
  steps="$(gh api "repos/${repo}/actions/runs/${run}/jobs?filter=all&per_page=100" \
    --jq ".jobs[].steps[]? | select(.name == \"$step\") | .conclusion")"
  if grep -qx success <<<"$steps" && git cat-file -e "$sent^{commit}" 2>/dev/null; then
    last="$sent"
    break
  fi
done <<<"$runs"

if [ -n "$last" ] && [ "$last" != "$commit" ] && git merge-base --is-ancestor "$commit" "$last"; then
  answer false "a newer commit is in TestFlight already: $last"
fi
[ "${BY_HAND:-}" != true ] || answer true "asked for by hand"
[ -n "$last" ] || answer true "no run is known that sent a build"
changed "$last" "$commit" || answer false "the $name is the same as in $last, which is in TestFlight"
answer true "the $name changed since $last"

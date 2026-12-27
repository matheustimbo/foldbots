#!/usr/bin/env bash
# Says whether CI has run whole, and passed, on the very files of a commit on main, so that the push need
# not run it again. Usage: scripts/ci-tested.sh <commit>, in a clone with its history. Prints `tested=true`
# or `tested=false` for $GITHUB_OUTPUT, and the reason on standard error.
#
# A squash merge of an up-to-date branch gives main the files the pull request's run had. It says true only when:
# - the commit came from one pull request, whose last commit has the same tree;
# - that last commit holds main as it was just before, so the merge that the run tested was that tree too;
# - the pull request was always against main: a run tests the merge with the base it had then;
# - a run of ci.yml for that pull request, against main, on its last commit passed, with no job skipped or let fail;
# - the push changes nothing that CI keeps between runs or that says how it runs: only a run on main
#   writes a cache that every pull request reads.
# Whatever it cannot find out is `false`: CI then runs.
set -euo pipefail

commit="$1"
repo="${GITHUB_REPOSITORY:-matheustimbo/foldbots}"

answer() {
  echo "$2" >&2
  echo "tested=$1"
  exit 0
}
trap 'answer false "could not find out: CI runs"' ERR

before="$(git rev-parse "${commit}^1")"
kept="$(git diff --name-only "$before" "$commit" -- .github Cargo.lock ':(glob)**/Cargo.toml' mise.toml pnpm-lock.yaml scripts/ci-tested.sh scripts/fetch-t3.sh)"
[ -z "$kept" ] || answer false "changes what CI keeps or how it runs: ${kept//$'\n'/ }"

pulls="$(gh api "repos/${repo}/commits/${commit}/pulls" --jq '.[] | select(.merged_at != null) | "\(.number) \(.head.sha)"')"
[ -n "$pulls" ] && [ "$(wc -l <<<"$pulls")" -eq 1 ] || answer false "not from one pull request"
read -r number head <<<"$pulls"

git fetch --quiet --no-tags origin "$head"
[ "$(git rev-parse "${head}^{tree}")" = "$(git rev-parse "${commit}^{tree}")" ] ||
  answer false "other files than those of pull request ${number}"
git merge-base --is-ancestor "$before" "$head" ||
  answer false "main moved on since pull request ${number} took it in"

moved="$(gh api --paginate "repos/${repo}/issues/${number}/timeline?per_page=100" --jq '.[] | select(.event == "base_ref_changed" or .event == "automatic_base_change_succeeded") | .event')"
[ -z "$moved" ] || answer false "pull request ${number} had another base before"

# Two pull requests can have one last commit, and other bases. The run's name says whose it is (ci.yml).
run="$(gh api "repos/${repo}/actions/workflows/ci.yml/runs?event=pull_request&status=success&head_sha=${head}&per_page=100" \
  --jq "[.workflow_runs[] | select(.display_title | startswith(\"PR ${number} into main: \")) | .id][0] // empty")"
[ -n "$run" ] || answer false "no run of pull request ${number} passed on ${head}"
other="$(gh api "repos/${repo}/actions/runs/${run}/jobs?per_page=100" --jq '[.jobs[] | select(.conclusion != "success") | .name] | join(", ")')"
[ -z "$other" ] || answer false "run ${run} did not run whole: ${other}"
answer true "run ${run} of pull request ${number} passed on these files"

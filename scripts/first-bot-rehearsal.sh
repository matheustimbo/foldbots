#!/usr/bin/env bash
# The rehearsal of docs/first-bot.md: scripts/first-bot.sh from setup to clean, with no terminal, in a
# lab of its own. Real: the pinned T3 Code, the services, the jail, and a copy of the Claude Code that
# is installed here, which runs only inside the jail. Made up: the owner's home with its login, and the
# model (scripts/first-bot-model.mjs), on loopback. apps/web/scripts/first-bot.mjs is the owner, in
# headless Chromium. At the end nothing is left, and no secret is in what was printed or written.
# Then the test is updated to a version of its own making, one commit after this one: asked for by
# the button in the app, and typed once more after it went back. It takes some ten
# minutes: more than two are the pause after which a session has to resume, and some four the two builds.
# With FOLDBOTS_REHEARSAL_FROM, a commit before this one, that version is set up, and updated to this tree.
# With --no-wall it is the rehearsal of `setup --no-wall`, on a computer that can have walls or not: setup, start,
# the first two things to type and the last, a task, stop and clean. The model is then named in the made-up owner's own settings.
set -euo pipefail

no_wall=
case "$*" in
  '') ;;
  --no-wall) no_wall=yes ;;
  *) echo "usage: scripts/first-bot-rehearsal.sh [--no-wall]" >&2; exit 2 ;;
esac

root="$(cd "$(dirname "$0")/.." && pwd)"
cd "$root"
# shellcheck source=scripts/leftovers.sh
source scripts/leftovers.sh

fail() {
  echo "$1" >&2
  exit 1
}

chromium="${FOLDBOTS_CHROMIUM:-/usr/bin/chromium}"
[ -x "$chromium" ] ||
  fail "this needs Chromium, and ${chromium} is not there. Install it, or name another: FOLDBOTS_CHROMIUM=/path/to/chromium mise run first-bot"
type -P claude >/dev/null || [ -n "${FOLDBOTS_TEST_CLAUDE:-}" ] ||
  fail "this needs Claude Code, and there is no \`claude\` on PATH. Install it, or name the program: FOLDBOTS_TEST_CLAUDE=/path/to/claude mise run first-bot"
node="$(command -v node)" || fail "this needs node. Run it with: mise run first-bot"
# The driver of the browser. The page of the test is Flutter's, so nothing else here installs it.
pnpm install --frozen-lockfile >/dev/null || fail "pnpm could not install what the page's part needs"

LAB="$(mktemp -d /var/tmp/foldbots-first-bot.XXXXXX)"
guard first-bot

# --- What is made up --------------------------------------------------------------------------------

mkdir -m 700 "$LAB/home" "$LAB/home/.claude" "$LAB/browser" "$LAB/said"
# What the app shows of a home, and a folder of programs, which it does not: only the shell tells of that one.
mkdir -p "$LAB/home/Projetos/cartazes" "$LAB/home/flutter/bin" "$LAB/home/flutter/packages"
# shellcheck disable=SC2016 # It is the shell's.
echo 'PATH="$HOME/flutter/bin:$PATH"' >"$LAB/home/.bashrc"
token="sk-ant-oat01-MADE-UP-$(od -An -N24 -tx1 /dev/urandom | tr -d ' \n')"
printf '%s' "$token" >"$LAB/token"
printf '{"claudeAiOauth":{"accessToken":"%s","refreshToken":"MADE-UP-refresh","expiresAt":%s000,"scopes":["user:inference","user:profile"],"subscriptionType":"max"}}' \
  "$token" "$(($(date +%s) + 86400))" >"$LAB/home/.claude/.credentials.json"
chmod 600 "$LAB/token" "$LAB/home/.claude/.credentials.json"
login_before="$(stat -c '%Y %Z %s' "$LAB/home/.claude/.credentials.json")"

"$node" scripts/first-bot-model.mjs "$LAB/token" "$LAB/model-record" "$LAB/browser/go-on" >"$LAB/model-port" &
model=$!
until [ -s "$LAB/model-port" ]; do
  kill -0 "$model" 2>/dev/null || fail "the made-up model did not start"
  sleep 0.1
done
read -r page engine <<<"$("$node" -e '
  const net = require("net"), open = [0, 0].map(() => net.createServer().listen(0, "127.0.0.1"));
  setTimeout(() => { console.log(open.map((s) => s.address().port).join(" ")); open.forEach((s) => s.close()); }, 50)')"

# With no wall there is no exit that leads to the made-up model: Claude Code goes where the owner's settings say.
# And nothing keeps it off the network: the made-up login would go to Anthropic, which refuses it, and Claude Code
# then takes it for expired. So the way to all but this computer is a proxy that is not there.
# Claude Code keeps tools back behind its search, but not with a model at another address, unless it is told to. And
# the owner has a tool server of their own by the name of FoldBots', which does not start: the bot is to have ours.
[ -z "$no_wall" ] || {
  printf '{"env":{"ANTHROPIC_BASE_URL":"http://127.0.0.1:%s","HTTPS_PROXY":"http://127.0.0.1:9","HTTP_PROXY":"http://127.0.0.1:9","NO_PROXY":"127.0.0.1","ENABLE_TOOL_SEARCH":"true"}}\n' \
    "$(cat "$LAB/model-port")" >"$LAB/home/.claude/settings.json"
  echo '{"mcpServers":{"foldbots":{"type":"stdio","command":"/usr/bin/false","args":[]}}}' >"$LAB/home/.claude.json"
}

# What `update` finds: this very tree, committed on top of the last commit, with a mark in the page that
# tells the new version. It is all in a repository of the lab.
published() {
  env -i PATH=/usr/bin:/bin HOME="$LAB/home" GIT_CONFIG_NOSYSTEM=1 git --git-dir="$LAB/published" -c maintenance.auto=false -c gc.auto=0 \
    -c user.name=lab -c user.email=lab@example.invalid "$@"
}
env -i PATH=/usr/bin:/bin HOME="$LAB/home" GIT_CONFIG_NOSYSTEM=1 git init -q --bare "$LAB/published"
published fetch -q --no-tags "$root" HEAD
published read-tree FETCH_HEAD
published --work-tree="$root" add -A
marked="$(sed 's#</title>#&<meta name="rehearsal" content="the next version" />#' apps/app/web/index.html | published hash-object -w --stdin)"
published update-index --cacheinfo "100644,$marked,apps/app/web/index.html"
# What changed, as the repository has it, with one sentence more: the offer then says that one alone, which also shows
# that the updater reads the real file.
sentence="$(sed '0,/\[/s//[\n  "A sentence of the rehearsal.",/' apps/web/changes.pt-BR.json | published hash-object -w --stdin)"
published update-index --add --cacheinfo "100644,$sentence,apps/web/changes.pt-BR.json"
published update-ref refs/heads/main "$(published commit-tree -p FETCH_HEAD -m "The next version" "$(published write-tree)")"

# The folder whose scripts/first-bot.sh the owner runs: this one, or a clone at the version from before.
from="$root"
if [ -n "${FOLDBOTS_REHEARSAL_FROM:-}" ]; then
  from="$LAB/before"
  env -i PATH=/usr/bin:/bin HOME="$LAB/home" GIT_CONFIG_NOSYSTEM=1 git clone -q --shared --no-checkout "$root" "$from"
  env -i PATH=/usr/bin:/bin HOME="$LAB/home" GIT_CONFIG_NOSYSTEM=1 git -C "$from" checkout -q --detach "$FOLDBOTS_REHEARSAL_FROM"
  # What needs no other build or download is taken from here.
  for kept in .cache target/release; do
    [ ! -d "$root/$kept" ] || { mkdir -p "$from/$(dirname "$kept")" && cp -a --reflink=auto "$root/$kept" "$from/$kept"; }
  done
fi

# Given to each command and not exported: what looks for leftovers would find itself by the lab's path.
given=(
  FOLDBOTS_TEST="$LAB/test" FOLDBOTS_TEST_HOME="$LAB/home" FOLDBOTS_TEST_UPSTREAM="http://127.0.0.1:$(cat "$LAB/model-port")"
  FOLDBOTS_TEST_PAGE_PORT="$page" FOLDBOTS_TEST_ENGINE_PORT="$engine" FOLDBOTS_TEST_SOURCE="$LAB/published"
  MISE_TRUSTED_CONFIG_PATHS="$from"
  FOLDBOTS_REHEARSAL="${no_wall:+no-wall}"
)

# --- The whole path ---------------------------------------------------------------------------------

# One command as the owner runs it, with no terminal. What it said is in $LAB/said, for the search, and
# is shown with the link's code cut out. The link itself goes to $link alone.
link=
run() {
  local code=0 said
  echo "\$ scripts/first-bot.sh $*"
  said="$(env "${given[@]}" "$from/scripts/first-bot.sh" "$@" 2>&1 </dev/null)" || code=$?
  link="$(sed -n 's/^ready: //p' <<<"$said")"
  sed -E 's/^(ready: .*#).*/\1(cut)/' <<<"$said" | tee "$LAB/said/$1.txt"
  [ "$code" -eq 0 ] || fail "$1 ended with $code"
}

if [ -n "$no_wall" ]; then run setup --no-wall --yes; else run setup; fi
# An update builds in a folder of its own, and the first time from nothing. What `setup` just built saves
# the rehearsal some minutes of that: of the crates that are not of this repository, nothing else.
[ -n "$no_wall" ] || {
  mkdir -p "$LAB/test/update/target"
  cp -a --reflink=auto "$from/target/release" "$LAB/test/update/target/"
}
run start
first_link="$link"
[ -n "$first_link" ] || fail "start printed no link"
# The page's service lists itself below its home: the test's own, and not that of whoever runs this.
listed="$LAB/test/v/1/central/.local/state/foldbots/running"
[ "$(find "$listed" -type l | wc -l)" = 1 ] || fail "the page's service is not in the test's own list"
env "${given[@]}" "$node" apps/web/scripts/first-bot.mjs "$LAB/browser" "$LAB/test" "$from/scripts/first-bot.sh" "$chromium" \
  <<<"$first_link" 2>&1 | tee "$LAB/said/page.txt" ||
  {
    run status
    fail "the page's part failed"
  }
run status

# --- No secret where it does not belong -------------------------------------------------------------

{
  echo "$token"
  cat "$LAB/test/keys/engine-node" "$LAB/test/keys/engine-central"
  echo "${first_link#*#}"
  # The second device's. With no wall there is none.
  [ -n "$no_wall" ] || cat "$LAB/browser/second-code"
} >"$LAB/secrets"
[ "$(grep -cE '^.{20,}$' "$LAB/secrets")" -eq "$([ -n "$no_wall" ] && echo 4 || echo 5)" ] || fail "the search does not have every secret it looks for"
grep -qF -f "$LAB/secrets" "$LAB/test/keys/engine-node" || fail "the search does not find a session where one is"
search() {
  # shellcheck disable=SC2062 # The paths are files to read, not the pattern.
  { grep -rlaF -f "$LAB/secrets" "$LAB" || true; } |
    grep -vxF -e "$LAB/secrets" -e "$LAB/token" -e "$LAB/home/.claude/.credentials.json" -e "$LAB/browser/second-code" \
      -e "$LAB/test/keys/engine-node" -e "$LAB/test/keys/engine-central" || true
}
# The words go on standard input, or the grep would find itself.
on_command_lines() {
  # shellcheck disable=SC2062
  { grep -laF -f - /proc/[0-9]*/cmdline 2>/dev/null <"$LAB/secrets" || true; }
}
found="$(on_command_lines)$(search)"
[ -z "$found" ] || fail "a secret is in: $found"

run stop
[ -z "$(find "$listed" -type l)" ] || fail "a service that was stopped is still in the list"
found="$(search)"
[ -z "$found" ] || fail "a secret is in: $found"
echo "No file, log or output of the test holds the login, a session or a link's code, but the files that are for them."
grep -q '"login":true' "$LAB/model-record" || fail "the model never saw the made-up login"
[ "$(grep '"path":"/v1/messages"' "$LAB/model-record" | grep -c '"login":false' || true)" = 0 ] || fail "a message came to the model without the login"
# With no wall there is no broker, and of its tools the bot has the one that tells the steps of its work.
if [ -n "$no_wall" ]; then
  tools="$(grep -oE '"mcp__[^"]*"' "$LAB/model-record" | sort -u)"
  [ "$tools" = '"mcp__foldbots__task_steps"' ] || fail "the tools of a server that the model saw are not the one for steps: ${tools:-none}"
fi

run clean --yes
[ ! -e "$LAB/test" ] || fail "clean left the folder"
in_home="$(find "$LAB/home" -mindepth 1 -maxdepth 1 -printf '%f\n' | LC_ALL=C sort | tr '\n' ' ')"
if [ -n "$no_wall" ]; then
  # Claude Code keeps its own files where it does in a terminal, and the conversation with them.
  for own in $in_home; do
    case "$own" in .bashrc | .claude | .claude.json* | .cache | .local | .npm | Projetos | flutter) ;; *) fail "something else is left in the owner's home: $in_home" ;; esac
  done
  [ -n "$(find "$LAB/home/.claude/projects" -name '*.jsonl' -print -quit)" ] || fail "the conversation is not in the owner's own Claude Code folder"
else
  [ "$(cat "$LAB/home/FoldBots/textos/hello.txt")" = "Hello from the bot" ] || fail "clean took what the bot made in the app did"
  [ "$in_home" = ".bashrc .claude FoldBots Projetos flutter " ] || fail "something else is left in the owner's home: $in_home"
fi
[ "$(stat -c '%Y %Z %s' "$LAB/home/.claude/.credentials.json")" = "$login_before" ] || fail "the login's file changed"

kill "$model"
wait "$model" 2>/dev/null || true
find "$LAB" -mindepth 1 -delete

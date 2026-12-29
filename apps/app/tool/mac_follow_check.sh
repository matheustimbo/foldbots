#!/usr/bin/env bash
# The cases of tool/mac_follow.sh, on Linux and on a Mac: when it builds, what it replaces, and what a kill leaves. The home,
# the repository and GitHub's answer are made up, in a temporary folder. launchd, the signing, the build and the app that
# runs are stand-ins, so nothing of the owner's has a part in it. What mac_trial.sh itself does: tool/mac_trial_check.sh.
#
#   apps/app/tool/mac_follow_check.sh [part...]     all of them, at once, or those: before after news open wrong both
#   hangs fvm asks ended owner
set -euo pipefail
cd "$(dirname "$0")/.."
for needed in git jq; do
  command -v "$needed" >/dev/null || { echo "FAIL this needs $needed: sudo apt-get install -y $needed, or brew install $needed" >&2; exit 1; }
done
if [ "$#" != 1 ]; then
  # shellcheck source=scripts/at-once.sh
  source ../../scripts/at-once.sh
  [ "$#" -gt 0 ] || set -- before after owner open news wrong hangs both fvm asks ended
  for part in "$@"; do at_once "$part" tool/mac_follow_check.sh "$part"; done
  all_ended
  exit
fi

lab="$(cd "$(mktemp -d)" && pwd -P)"
export LAB="$lab"
trap 'rm -rf "$lab"' EXIT
home="$lab/home"
state="$home/.foldbots-mac"
app="$home/Applications/FoldBots.app"
beside="$home/Applications/FoldBots new.app"
origin="$lab/origin"
label=dev.foldbots.mac-follow
mkdir -p "$lab/bin" "$origin"

# --- The stand-ins

stand_in() { cat >"$lab/bin/$1"; chmod +x "$lab/bin/$1"; }
stand_in uname <<<'echo Darwin'
# The hash of a bundle is that of what is in it.
stand_in codesign <<'SH'
#!/usr/bin/env bash
version="${*: -1}/Contents/MacOS/FoldBots"
[ -f "$version" ] || exit 1
echo "Identifier=$(cat "${*: -1}/identifier" 2>/dev/null || echo dev.foldbots.app)" >&2
echo "CDHash=$(git hash-object "$version")" >&2
SH
# $LAB/open has the process that has the app open.
stand_in lsof <<'SH'
#!/usr/bin/env bash
[ -s "$LAB/open" ] && kill -0 "$(cat "$LAB/open")" 2>/dev/null && cat "$LAB/open"
SH
stand_in osascript <<'SH'
#!/usr/bin/env bash
echo "${*: -1}" >>"$LAB/told"
SH
stand_in df <<'SH'
#!/usr/bin/env bash
printf 'Filesystem 1024-blocks Used Available Capacity Mounted\n/dev/x 9 9 %s 9%% /\n' "$(cat "$LAB/free" 2>/dev/null || echo 99999999)"
SH
stand_in curl <<'SH'
#!/usr/bin/env bash
echo "$*" >>"$LAB/curled"
# The owner's own settings are not read, and nothing but https is spoken, for so long at most.
[[ "$*" == "-q "*"--proto =https --max-time "* ]] || { echo "curl was asked in another way" >>"$LAB/told"; exit 2; }
[ ! -e "$LAB/api-fails" ] || exit 22
cat "$LAB/runs"
SH
stand_in ditto <<<'cp -Rp "$1" "$2"'
stand_in fvm <<'SH'
#!/usr/bin/env bash
echo "$*" >>"$LAB/fvm"
[ ! -e "$LAB/fvm-fails" ] || exit 1
mkdir -p "$HOME/fvm/versions/$2/bin/cache"
printf '{"frameworkVersion": "%s"}\n' "$2" >"$HOME/fvm/versions/$2/bin/cache/flutter.version.json"
SH
# The seconds pass at once, and in the one that $LAB/quits names the owner quits the app.
stand_in sleep <<'SH'
#!/usr/bin/env bash
if [ -e "$LAB/quits" ]; then
  left="$(cat "$LAB/quits")"
  echo $((left - 1)) >"$LAB/quits"
  [ "$left" -gt 1 ] || { rm "$LAB/quits"; kill "$(cat "$LAB/open")"; }
fi
/bin/sleep 0.02
SH
# Every change of the state ends in a move. The one that $LAB/kill-at names is where the power goes: before it, or after.
stand_in mv <<'SH'
#!/usr/bin/env bash
if [ -e "$LAB/kill-at" ]; then
  read -r left when <"$LAB/kill-at"
  echo "$((left - 1)) $when" >"$LAB/kill-at"
  if [ "$left" = 1 ]; then
    [ "$when" = before ] || /bin/mv "$@"
    kill -KILL "$(cat "$LAB/ticks")" "$PPID" 2>/dev/null
    exit 1
  fi
fi
exec /bin/mv "$@"
SH
# launchd: `tick` runs when it is asked to, never two at once.
stand_in launchctl <<'SH'
#!/usr/bin/env bash
echo "$*" >>"$LAB/launched"
case "$1" in
  print) [ -e "$LAB/loaded" ] ;;
  bootout) rm -f "$LAB/loaded" ;;
  bootstrap)
    [ ! -e "$LAB/nobody-there" ] && [ -f "$3" ] || exit 5
    touch "$LAB/loaded"
    "$LAB/tick" >/dev/null 2>&1 </dev/null &
    ;;
  kickstart) "$LAB/tick" >/dev/null 2>&1 </dev/null & ;;
esac
SH
cat >"$lab/tick" <<'SH'
#!/usr/bin/env bash
# Not with mkdir: the one of uutils, which Ubuntu has, lets two make the same folder.
(set -C; : >"$LAB/one-at-a-time") 2>/dev/null || exit 0
code=0
# Who asks while one goes is answered in the next minute, which here comes at once.
while :; do
  bash -c 'echo $$ >"$LAB/ticks"; exec env FOLDBOTS_MAC_TICK=dev.foldbots.mac-follow bash "$HOME/.foldbots-mac/mac_follow.sh" tick' || code=$?
  [ "$code" = 0 ] && [ -e "$HOME/.foldbots-mac/request" ] || break
done
rm "$LAB/one-at-a-time"
exit "$code"
SH
chmod +x "$lab/tick"

# --- The repository and GitHub

git_lab() { git -C "$origin" -c user.name=lab -c user.email=lab@example.com -c commit.gpgsign=false "$@"; }
git init -q -b main "$origin"
git clone -q --bare "$origin" "$lab/bare" 2>/dev/null
mkdir -p "$origin/apps/app/tool" "$origin/apps/app/lib" "$origin/scripts" "$origin/docs"
cp ../../scripts/ci-areas.sh "$origin/scripts/"
# Slow to end after the line that is looked for, as on a computer that is busy.
printf '/bin/sleep 0.1\necho more=false\n' >>"$origin/scripts/ci-areas.sh"
cp tool/mac_follow.sh tool/flutter.sh "$origin/apps/app/tool/"
echo '{"flutter": "9.9.9"}' >"$origin/.fvmrc"
# It keeps to what the real one promises: its two ways, its statuses, one line of what is wrong, and moves that are undone.
cat >"$origin/apps/app/tool/mac_trial.sh" <<'SH'
#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
apps="$HOME/Applications" log="$HOME/Library/Logs/FoldBots/mac_trial.log"
mkdir -p "$apps" "$(dirname "$log")"
echo "$1 $(git rev-parse HEAD)" >>"$LAB/trials"
echo "signed by Somebody (ABCDE12345)" >"$log"
stop() { echo "FAIL $2" >&2; exit "$1"; }
[ ! -e "$LAB/busy" ] || stop 75 "another run is going"
if [ -e "$apps/.aside" ] && [ ! -e "$apps/FoldBots.app" ]; then mv "$apps/.aside" "$apps/FoldBots.app"; fi
rm -rf "$apps/.aside"
case "$1" in
  --beside)
    [ ! -e "$LAB/build-fails" ] || stop 1 "the build failed, and nothing was replaced"
    if [ -e "$LAB/build-hangs" ]; then
      trap 'echo ended >"$LAB/build-ended"; [ -s "$LAB/build-hangs" ] || exit 1' TERM
      echo $$ >"$LAB/building"
      while :; do /bin/sleep 0.05; done
    fi
    rm -rf "$apps/.made"
    mkdir -p "$apps/.made/Contents/MacOS"
    git rev-parse HEAD >"$apps/.made/Contents/MacOS/FoldBots"
    rm -rf "$apps/FoldBots new.app"
    mv "$apps/.made" "$apps/FoldBots new.app"
    ;;
  --swap)
    [ ! -e "$LAB/swap-fails" ] || stop 1 "the signature is not whole"
    [ -z "$(lsof || true)" ] || stop 75 "FoldBots is running"
    [ ! -e "$apps/FoldBots.app" ] || mv "$apps/FoldBots.app" "$apps/.aside"
    mv "$apps/FoldBots new.app" "$apps/FoldBots.app"
    rm -rf "$apps/.aside"
    ;;
esac
echo ok
SH
chmod +x "$origin/apps/app/tool/"*.sh

# commit <path>: one of main that changes it. Its hash goes to $made.
commit() {
  echo "$RANDOM$RANDOM" >>"$origin/$1"
  git_lab add -A
  git_lab commit -qm "change $1"
  git_lab push -q -f "$lab/bare" main
  made="$(git_lab rev-parse HEAD)"
}
# passed <commit>...: the runs that GitHub names, the newest first.
passed() {
  local one
  for one in "$@"; do
    printf '{"head_sha": "%s", "event": "push", "head_branch": "main", "status": "completed", "conclusion": "success"}\n' "$one"
  done | jq -s '{workflow_runs: .}' >"$lab/runs"
}
mkdir "$lab/hooks"
printf '#!/bin/sh\ncase "$PWD" in */.foldbots-mac/*) touch "$LAB/hooked" ;; esac\n' >"$lab/hooks/post-checkout"
chmod +x "$lab/hooks/post-checkout"
commit apps/app/lib/main.dart
first="$made"

# The address of the script leads to the repository of the lab, and nothing else of git's settings counts.
export GIT_CONFIG_COUNT=1 GIT_CONFIG_KEY_0="url.$lab/bare.insteadOf" GIT_CONFIG_VALUE_0="https://github.com/matheustimbo/foldbots.git"
export HOME="$home" PATH="$lab/bin:$PATH"
unset FOLDBOTS_FLUTTER FVM_CACHE_PATH

# --- What the cases say

fail() {
  echo "FAIL $1" >&2
  sed 's/^/     /' "$lab/said" "$state/log" >&2 2>/dev/null || true
  exit 1
}
close_app() { [ ! -s "$lab/open" ] || { kill "$(cat "$lab/open")" 2>/dev/null; wait "$(cat "$lab/open")" 2>/dev/null; } || true; rm -f "$lab/open"; }
open_app() { /bin/sleep 60 & echo $! >"$lab/open"; }
fresh() {
  close_app
  idle
  rm -rf "$home" "$lab"/{told,free,curled,api-fails,fvm,fvm-fails,hooked,quits,kill-at,loaded,launched,nobody-there,one-at-a-time,trials,busy,build-fails,build-hangs,building,build-ended,swap-fails}
  mkdir -p "$home"
  # A setting of the owner's git, which the clone is to know nothing of.
  printf '[core]\n\thooksPath = %s\n' "$lab/hooks" >"$home/.gitconfig"
  : >"$lab/said"
  git_lab reset -q --hard "$first"
  git_lab push -q -f "$lab/bare" main
  passed "$first"
}
does() { bash "$state/mac_follow.sh" "$1" >"$lab/said" 2>&1; }
# The next minute, and the next one in which it is time to look.
minute() { idle; "$lab/tick" || fail "$1: a round failed"; }
later() { idle; echo 0 >"$state/looked"; minute "$1"; }
# A command is answered before the round that it began has ended.
idle() {
  for _ in $(seq 400); do [ -e "$lab/one-at-a-time" ] || return 0; /bin/sleep 0.05; done
  fail "a round does not end"
}
installed() {
  fresh
  bash tool/mac_follow.sh on >"$lab/said" 2>&1 || fail "on"
  [ "$(there)" = "$first" ] || fail "on: the app is not there"
  rm -f "$lab/trials" "$lab/curled"
}
there() { cat "$app/Contents/MacOS/FoldBots" 2>/dev/null || true; }
waiting() { cat "$beside/Contents/MacOS/FoldBots" 2>/dev/null || true; }
is() { [ "$(there)" = "$1" ] || fail "$2: the app is not the one it has to be"; }
builds() { cat "$lab/trials" 2>/dev/null | grep -c -- --beside || true; }
built() { [ "$(builds)" = "$1" ] || fail "$2: it built $(builds) times, and not $1"; }
told() { [ "$(cat "$lab/told" 2>/dev/null | wc -l)" -eq "$1" ] || fail "$2: the owner was not told $1 times"; }
says() { grep -qF -- "$1" "$lab/said" || fail "$2: it does not say \"$1\""; }
# An hour or more after the last failure.
hour_later() {
  local file a b
  for file in "$state"/failed-*; do
    [ ! -e "$file" ] || { read -r a b _ <"$file"; echo "$a $b 1" >"$file"; }
  done
  later "$1"
}
swaps() { grep -c -- --swap "$lab/trials" || true; }

# --- The cases

news_cases() {
  fresh
  bash tool/mac_follow.sh on >"$lab/said" 2>&1 || fail "first install"
  is "$first" "first install"
  says "installed ${first:0:7}" "first install"
  [ "$(cat "$lab/fvm")" = "install 9.9.9 --setup" ] || fail "first install: not the Flutter that is pinned"
  [ "$(readlink "$home/.local/bin/foldbots-mac")" = "$state/mac_follow.sh" ] || fail "first install: no command"
  if command -v plutil >/dev/null; then plutil -lint -s "$home/Library/LaunchAgents/$label.plist" || fail "first install: the agent's file"; fi
  ! grep -rq ABCDE12345 "$lab/said" "$state/log" || fail "first install: the team's id was said"
  [ ! -e "$lab/hooked" ] || fail "first install: a hook of the owner's git ran"
  echo "ok on: installs the newest commit that passed, with the Flutter that is pinned"

  rm "$lab/trials" "$lab/curled"
  minute "nothing new"
  later "nothing new"
  [ ! -e "$lab/trials" ] && [ ! -e "$lab/curled" ] || fail "nothing new: it built, or asked GitHub which commits passed"
  bash tool/mac_follow.sh on >"$lab/said" 2>&1 || fail "on again"
  [ "$(grep -c bootstrap "$lab/launched")" = 1 ] || fail "on again: launchd was told anew"
  built 0 "on again"
  echo "ok builds nothing when nothing is new, and on is right to run again"

  commit apps/app/lib/main.dart
  minute "not yet time"
  built 0 "not yet time"
  later "CI has not passed"
  is "$first" "CI has not passed"
  built 0 "CI has not passed"
  # A run that is not a success, not of main or not of a push says nothing, whatever the address asked for.
  jq -n --arg sha "$made" '{workflow_runs: [
    {head_sha: $sha, event: "push", head_branch: "main", status: "completed", conclusion: "cancelled"},
    {head_sha: $sha, event: "push", head_branch: "main", status: "completed", conclusion: "failure"},
    {head_sha: $sha, event: "push", head_branch: "main", status: "in_progress", conclusion: null},
    {head_sha: $sha, event: "push", head_branch: "other", status: "completed", conclusion: "success"},
    {head_sha: $sha, event: "pull_request", head_branch: "main", status: "completed", conclusion: "success"}]}' >"$lab/runs"
  later "no run that counts"
  built 0 "no run that counts"
  does status; says "no commit of main has passed CI" "no run that counts"
  echo "ok waits while CI runs, was cancelled or failed"

  commit apps/app/lib/main.dart
  passed "$made" "$first"
  target="$made"
  commit apps/app/lib/main.dart
  later "jumps"
  is "$target" "jumps"
  built 1 "jumps"
  told 0 "jumps"
  echo "ok jumps over the commits between, to the newest that passed"

  passed "$made"
  later "the last"
  is "$made" "the last"
  before="$made"
  commit docs/a.md
  passed "$made"
  later "the same app"
  is "$before" "the same app"
  built 2 "the same app"
  does status; says "the app is the same at ${made:0:7}" "the same app"
  # What is compared is all since the last build, and not the last commit alone.
  commit apps/app/lib/main.dart
  commit docs/a.md
  passed "$made"
  later "the same app, and before it another"
  is "$made" "the same app, and before it another"
  echo "ok builds nothing for commits that do not change the Mac app"

  for wrong in "${first:0:39}" "$first; touch $lab/ran" "--upload-pack=x" "$(printf '0%.0s' $(seq 40))"; do
    commit apps/app/lib/main.dart
    passed "$wrong"
    later "a commit that is none"
  done
  # One of another branch, that has all of main and is in the clone.
  git_lab checkout -q --detach
  echo 1 >"$origin/apps/app/lib/elsewhere.dart"
  git_lab add -A
  git_lab commit -qm elsewhere
  passed "$(git_lab rev-parse HEAD)"
  git_lab push -q "$lab/bare" HEAD:refs/heads/elsewhere
  git_lab checkout -q main
  git -C "$state/clone" fetch -q "$lab/bare" elsewhere
  later "a commit of another branch"
  passed "$first"
  later "an older commit"
  built 3 "a commit that is none"
  [ ! -e "$lab/ran" ] || fail "a commit that is none: it ran"
  # main that was written anew does not have what is installed.
  git_lab reset -q --hard "$first"
  commit apps/app/lib/main.dart
  passed "$made"
  later "another main"
  built 3 "another main"
  does status; says "rm $state/seen $state/installed" "another main"
  rm "$state/seen" "$state/installed"
  later "another main, and what it says was done"
  is "$made" "another main, and what it says was done"
  echo "ok takes only a commit of main that is newer than what is installed"
}

open_cases() {
  installed
  commit apps/app/lib/main.dart; passed "$made"
  open_app
  later "open"
  is "$first" "open"
  [ "$(waiting)" = "$made" ] || fail "open: the new one does not wait"
  kill -0 "$(cat "$lab/open")" || fail "open: it ended the app"
  does status; says "waits until you quit" "open"; says "ready:     ${made:0:7}" "open"
  later "open, again"
  built 1 "open, again"
  close_app
  minute "closed"
  is "$made" "closed"
  [ -z "$(waiting)" ] || fail "closed: one is still beside"
  built 1 "closed"
  echo "ok an app that is open stays, and the new one takes its place once it is closed"

  commit apps/app/lib/main.dart; passed "$made"
  open_app
  echo 20 >"$lab/quits"
  later "closed for a moment"
  is "$made" "closed for a moment"
  echo "ok sees that the app was closed within the same minute"

  commit apps/app/lib/main.dart; passed "$made"
  open_app
  later "a newer one while one waits"
  commit apps/app/lib/main.dart; passed "$made"
  later "a newer one while one waits"
  [ "$(waiting)" = "$made" ] || fail "a newer one while one waits: the older one is there"
  # Somebody puts another there by hand. It is not the one that was built here.
  mkdir -p "$beside/Contents/MacOS"; echo by-hand >"$beside/Contents/MacOS/FoldBots"
  close_app
  minute "not what was staged"
  [ "$(there)" != by-hand ] || fail "not what was staged: it was installed"
  does now || fail "not what was staged: now"
  is "$made" "not what was staged: now"
  echo "ok a newer one takes the place of the one that waits, and only what was built here is installed"

  commit apps/app/lib/main.dart; passed "$made"
  before="$(there)"
  touch "$lab/busy"
  later "another run of mac_trial.sh"
  is "$before" "another run of mac_trial.sh"
  told 0 "another run of mac_trial.sh"
  [ ! -e "$state/failed-swap" ] && [ ! -e "$state/failed-build" ] || fail "another run of mac_trial.sh: it counts as a failure"
  rm "$lab/busy"
  later "another run of mac_trial.sh ended"
  is "$made" "another run of mac_trial.sh ended"
  echo "ok waits for another run of mac_trial.sh"

  commit apps/app/lib/main.dart; passed "$made"
  target="$made"
  open_app
  later "the clone is gone"
  commit apps/app/lib/main.dart
  rm -rf "$state/clone"
  close_app
  minute "the clone is gone"
  is "$target" "the clone is gone"
  [ "$(tail -n 1 "$lab/trials")" = "--swap $target" ] || fail "the clone is gone: it ran a script of a commit whose CI did not pass"
  echo "ok runs no script of a commit whose CI did not pass, also when the clone is made anew"
}

wrong_cases() {
  installed
  commit apps/app/lib/main.dart; passed "$made"
  touch "$lab/build-fails"
  later "a build that fails"
  later "a build that fails"
  is "$first" "a build that fails"
  built 1 "a build that fails"
  told 1 "a build that fails"
  does status; says "failed:    the build of ${made:0:7}" "a build that fails"; says "$state/failed.log" "a build that fails"
  ! grep -q ABCDE12345 "$lab/said" "$state/log" "$lab/told" || fail "a build that fails: the team's id was said"
  grep -q ABCDE12345 "$state/failed.log" || fail "a build that fails: its log was not kept"
  [ -z "$(find "$state/failed.log" -perm -040 -o -perm -004)" ] || fail "a build that fails: others can read its log"
  hour_later "an hour after"
  hour_later "two hours after"
  built 3 "two hours after"
  hour_later "three hours after"
  built 3 "three hours after"
  told 1 "three hours after"
  does status; says "foldbots-mac now" "three hours after"
  does now || fail "now, after failures"
  built 4 "now, after failures"
  says "failed: the build failed" "now, after failures"
  commit apps/app/lib/main.dart; passed "$made"
  later "a newer one that fails"
  built 5 "a newer one that fails"
  told 2 "a newer one that fails"
  rm "$lab/build-fails"
  does now || fail "now, repaired"
  is "$made" "now, repaired"
  [ ! -e "$state/failed-build" ] || fail "now, repaired: the failure is still there"
  does status; ! grep -q "^failed\|failed.log" "$lab/said" || fail "now, repaired: status still says that it failed"
  echo "ok a build that fails keeps the app, is told once, and is tried three times, an hour apart, or now"

  before="$made"
  commit apps/app/lib/main.dart; passed "$made"
  touch "$lab/swap-fails"
  later "a swap that fails"
  minute "a swap that fails"
  is "$before" "a swap that fails"
  [ "$(swaps)" = 2 ] || fail "a swap that fails: it was tried each minute"
  told 3 "a swap that fails"
  rm "$lab/swap-fails"
  does now || fail "a swap that failed, now"
  is "$made" "a swap that failed, now"
  echo "ok a swap that fails is not tried each minute"

  before="$made"
  commit apps/app/lib/main.dart; passed "$made"
  rm "$lab/trials" "$lab/told"
  echo 9999999 >"$lab/free"
  later "a full disk"
  later "a full disk"
  is "$before" "a full disk"
  built 0 "a full disk"
  told 1 "a full disk"
  rm "$lab/free"
  later "room again"
  is "$made" "room again"
  echo "ok a disk with no room is told once, and it goes on when there is room"

  before="$made"
  commit apps/app/lib/main.dart; passed "$made"
  rm "$lab/told"
  mv "$lab/bare" "$lab/away"
  echo 1 >"$state/reached"
  later "offline"
  does status; says "GitHub did not answer" "offline"
  does now || fail "offline: now"
  says "GitHub was not reached" "offline"
  mv "$lab/away" "$lab/bare"
  touch "$lab/api-fails"
  later "the API does not answer"
  is "$before" "offline"
  told 0 "offline"
  [ ! -e "$state/failed-build" ] || fail "offline: it counts as a failure"
  rm "$lab/api-fails"
  later "online again"
  is "$made" "online again"
  echo "ok no network is no failure, and status says so"
}

both_cases() {
  installed
  commit apps/app/lib/main.dart; passed "$made"
  touch "$lab/swap-fails"
  later "a swap that fails, and then a build"
  commit apps/app/lib/main.dart; passed "$made"
  touch "$lab/build-fails"
  for _ in 1 2 3 4 5 6; do later "both fail"; hour_later "both fail, an hour later"; done
  [ "$(swaps)" -le 3 ] || fail "both fail: $(swaps) swaps were tried"
  [ "$(builds)" -le 4 ] || fail "both fail: it built $(builds) times"
  told 2 "both fail"
  rm "$lab/swap-fails" "$lab/build-fails"
  does now || fail "both, repaired"
  is "$made" "both, repaired"
  echo "ok a swap and a build that both fail are each tried three times, and told once"
}

hangs_cases() {
  local before pid deaf
  installed
  before="$first"
  commit apps/app/lib/main.dart; passed "$made"
  # A build of a minute at most, for the case. It ends when it is told to, and the next has to be killed.
  sed 's/run_long 45 /run_long 1 /' "$state/mac_follow.sh" >"$lab/short"
  ! cmp -s "$lab/short" "$state/mac_follow.sh" || fail "a build that hangs: there is no limit"
  cp "$lab/short" "$state/mac_follow.sh"
  for deaf in "" deaf; do
    rm -f "$lab/build-ended" "$lab/building"
    printf '%s' "$deaf" >"$lab/build-hangs"
    echo built >"$state/clone/apps/app/build" # what a build leaves, which git ignores
    echo /apps/app/build >"$state/clone/.git/info/exclude"
    hour_later "a build that hangs"
    pid="$(cat "$lab/building")"
    ! kill -0 "$pid" 2>/dev/null || fail "a build that hangs: it still runs"
    [ -e "$lab/build-ended" ] || fail "a build that hangs: it was not told to end"
    is "$before" "a build that hangs"
  done
  told 1 "a build that hangs"
  does status; says "took more than" "a build that hangs"
  [ ! -e "$state/clone/apps/app/build" ] || fail "the build after one that failed: it begins with what that left"
  rm "$lab/build-hangs"
  hour_later "a build that hung"
  is "$made" "a build that hung"
  echo "ok a build that hangs is ended, and is a failure"
}

fvm_cases() {
  local before rest
  installed
  before="$first"
  echo '{"flutter": "9.9.10"}' >"$origin/.fvmrc"
  commit apps/app/lib/main.dart; passed "$made"
  touch "$lab/fvm-fails"
  for _ in 1 2 3 4 5; do hour_later "fvm fails"; done
  later "fvm fails, within the hour"
  [ "$(grep -c 9.9.10 "$lab/fvm")" = 5 ] || fail "fvm fails: it was tried $(grep -c 9.9.10 "$lab/fvm") times"
  told 0 "fvm fails"
  is "$before" "fvm fails"
  # What waits for six hours is told, one time.
  read -r _ rest <"$state/not-now" || true
  echo "$(($(date +%s) - 21700))${rest:+ $rest}" >"$state/not-now"
  hour_later "fvm fails for long"
  hour_later "fvm fails for long"
  told 1 "fvm fails for long"
  rm "$lab/fvm-fails"
  hour_later "fvm goes"
  is "$made" "fvm goes"
  [ ! -e "$state/not-now" ] || fail "fvm goes: it still counts the hours"
  echo "ok fvm that fails is tried each hour, and told once after six hours"

  commit apps/app/lib/main.dart; passed "$made"
  rm "$lab/told"
  open_app
  later "open for long"
  [ ! -e "$state/not-now" ] || fail "open for long: it counts the hours"
  # What was in the way before is not any more, once the open app is what it waits for.
  echo "$(($(date +%s) - 21700))" >"$state/not-now"
  later "open, after something else"
  [ ! -e "$state/not-now" ] || fail "open, after something else: it still counts the hours"
  close_app
  echo "ok an app that is open for long is not told"
}

asks_cases() {
  local pid second
  installed
  # Two ask while a round goes: the later one is answered, and the first does not wait for ever.
  open_app
  touch "$lab/loaded"
  : >"$lab/one-at-a-time"
  bash "$state/mac_follow.sh" now >"$lab/first" 2>&1 & pid=$!
  for _ in $(seq 100); do [ ! -e "$state/request" ] || break; /bin/sleep 0.05; done
  bash "$state/mac_follow.sh" now >"$lab/second" 2>&1 & second=$!
  for _ in $(seq 100); do kill -0 "$pid" 2>/dev/null || break; /bin/sleep 0.05; done
  ! kill -0 "$pid" 2>/dev/null || { kill "$pid" "$second"; fail "two that ask: the first waits for ever"; }
  grep -q "another command" "$lab/first" || fail "two that ask: the first does not say why it ends"
  rm "$lab/one-at-a-time"
  "$lab/tick"
  wait "$second" || fail "two that ask: the second"
  close_app
  echo "ok of two commands the later one is answered, and the first ends"
}

# killed <before|after>: the power goes at each move, while one app takes the place of another.
killed() {
  local when="$1" at=0 left
  installed
  commit apps/app/lib/main.dart; passed "$made"
  echo 0 >"$state/looked"
  mv "$home" "$lab/kept"
  while :; do
    at=$((at + 1))
    rm -rf "$home"
    cp -Rp "$lab/kept" "$home"
    echo "$at $when" >"$lab/kill-at"
    "$lab/tick" 2>/dev/null || true
    read -r left _ <"$lab/kill-at"
    rm -rf "$lab/kill-at" "$lab/one-at-a-time"
    [ "$left" -le 0 ] || break
    case "$(there)" in "$first" | "$made" | "") ;; *) fail "killed $when move $at: the app is neither" ;; esac
    later "killed $when move $at"
    [ "$(there)" = "$made" ] && [ ! -e "$state/staged" ] || later "killed $when move $at, again"
    is "$made" "killed $when move $at"
    [ "$(cat "$state/previous/FoldBots.app/Contents/MacOS/FoldBots")" = "$first" ] || fail "killed $when move $at: the app of before is not kept"
    [ "$(cat "$state/previous/commit")" = "$first" ] || fail "killed $when move $at: it is not known which the app of before is"
    [ ! -e "$beside" ] || fail "killed $when move $at: one is still beside"
    [ ! -e "$state/staged" ] && [ ! -e "$state/keeping" ] || fail "killed $when move $at: it is not done"
    told 0 "killed $when move $at"
  done
  rm -rf "$lab/kept"
  [ "$at" -gt 10 ] || fail "killed $when: only $at moves were seen"
  echo "ok a kill $when any change of the state is put right by the next rounds ($((at - 1)) of them)"
}
before_cases() { killed before; }
after_cases() { killed after; }

ended_cases() {
  local round
  installed
  commit apps/app/lib/main.dart; passed "$made"
  touch "$lab/build-hangs"
  echo 0 >"$state/looked"
  "$lab/tick" & round=$!
  for _ in $(seq 200); do [ ! -e "$lab/building" ] || break; /bin/sleep 0.05; done
  kill -TERM "$(cat "$lab/ticks")"
  wait "$round" || true
  [ -e "$lab/build-ended" ] || fail "ended during a build: the build was not told"
  is "$first" "ended during a build"
  rm "$lab/build-hangs"
  touch "$state/clone/.git/index.lock"
  mkdir -p "$state/clone.new" "$state/keeping"
  later "after one that was ended"
  is "$made" "after one that was ended"
  echo "ok a build is ended with it, and what git left locked is put right"

  # What was asked for is done by the next one when the first was killed.
  commit apps/app/lib/main.dart; passed "$made"
  echo "now 1-1" >"$state/request"
  echo "2 after" >"$lab/kill-at"
  "$lab/tick" 2>/dev/null || true
  rm -rf "$lab/kill-at" "$lab/one-at-a-time"
  minute "asked and killed"
  is "$made" "asked and killed"
  [ "$(cat "$state/answered")" = 1-1 ] || fail "asked and killed: it was not answered"
  echo "ok what was asked for is not lost in a kill"
}

owner_cases() {
  installed
  does back || fail "back with none before"
  says "there is no app of before" "back with none before"
  commit apps/app/lib/main.dart; passed "$made"
  bad="$made"
  later "the bad one"
  is "$bad" "the bad one"
  open_app
  does back || fail "back"
  says "waits until you quit" "back"
  is "$bad" "back, while it is open"
  later "back, while it is open"
  [ "$(waiting)" = "$first" ] || fail "back, while it is open: another took its place"
  close_app
  minute "back"
  is "$first" "back"
  rm -f "$lab/trials"
  later "held"
  commit docs/a.md; passed "$made"
  later "held, and the app is the same"
  is "$first" "held"
  built 0 "held"
  does status; says "you put it back" "held"
  commit apps/app/lib/main.dart; passed "$made"
  later "back, and a newer one"
  is "$made" "back, and a newer one"
  echo "ok back puts the app of before back, and holds what it left until a newer one"

  newest="$made"
  does back || fail "back again"
  is "$first" "back again"
  does now || fail "now, after back"
  is "$newest" "now, after back"
  open_app
  does back || fail "back, and then now"
  does now || fail "back, and then now"
  close_app
  minute "back, and then now"
  is "$newest" "back, and then now"
  echo "ok now undoes a back"

  echo by-hand >"$app/Contents/MacOS/FoldBots"
  later "by hand"
  is by-hand "by hand"
  does status; says "another one, put there by hand" "by hand"
  commit apps/app/lib/main.dart; passed "$made"
  later "by hand, and a newer one"
  is "$made" "by hand, and a newer one"
  does back || fail "back to the one by hand"
  is by-hand "back to the one by hand"
  does status; says "put there by hand" "back to the one by hand"
  echo "ok an app that was put there by hand stays until the next commit, and is kept as the one of before"

  does now || fail "a new script"
  echo "# newer" >>"$origin/apps/app/tool/mac_follow.sh"
  commit apps/app/lib/main.dart; passed "$made"
  later "a new script"
  cmp -s "$origin/apps/app/tool/mac_follow.sh" "$state/mac_follow.sh" || fail "a new script: it is still the old one"
  # One that cannot be read, and one that can and ends badly when it runs.
  for bad in 'if' 'echo "${nothing}"'; do
    { sed -n '1,/^set -euo/p' tool/mac_follow.sh; echo "$bad"; sed '1,/^set -euo/d' tool/mac_follow.sh; } >"$origin/apps/app/tool/mac_follow.sh"
    commit apps/app/lib/main.dart; passed "$made"
    later "a script that is broken"
    is "$made" "a script that is broken"
    ! cmp -s "$origin/apps/app/tool/mac_follow.sh" "$state/mac_follow.sh" || fail "a script that is broken: it was taken"
  done
  cp tool/mac_follow.sh "$origin/apps/app/tool/"
  commit docs/a.md; passed "$made"
  later "a new script alone"
  cmp -s tool/mac_follow.sh "$state/mac_follow.sh" || fail "a new script alone: it is still the old one"
  echo "ok brings its own script up to date, and not one that is broken"

  ! bash "$state/mac_follow.sh" tick >"$lab/said" 2>&1 || fail "tick by hand"
  does off || fail "off"
  is "$(cat "$app/Contents/MacOS/FoldBots")" "off"
  [ -e "$app" ] && [ -d "$state" ] || fail "off: the app or the folder is gone"
  [ ! -e "$lab/loaded" ] && [ ! -e "$home/Library/LaunchAgents/$label.plist" ] && [ ! -L "$home/.local/bin/foldbots-mac" ] || fail "off: something is still on"
  says "rm -r $state" "off"
  ! does now || fail "now, when it is off"
  says "it is off" "now, when it is off"
  does status || fail "status, when it is off"
  echo "ok off leaves the app, and says what to delete"

  fresh
  mkdir -p "$home/.local/bin"; echo theirs >"$home/.local/bin/foldbots-mac"
  ! bash tool/mac_follow.sh on >"$lab/said" 2>&1 || fail "another command of that name"
  [ "$(cat "$home/.local/bin/foldbots-mac")" = theirs ] && [ ! -e "$lab/loaded" ] || fail "another command of that name: it was changed"
  rm "$home/.local/bin/foldbots-mac"
  mkdir "$state"; echo theirs >"$state/file"
  ! bash tool/mac_follow.sh on >"$lab/said" 2>&1 || fail "another folder of that name"
  rm -r "$state"
  touch "$lab/nobody-there"
  ! bash tool/mac_follow.sh on >"$lab/said" 2>&1 || fail "nobody at the screen"
  says "signed in" "nobody at the screen"
  echo "ok on takes nothing that is not its own, and says when launchd does not take it"
}

case "$1" in
  before | after | news | open | wrong | both | hangs | fvm | asks | ended | owner) "$1_cases" ;;
  *) echo "FAIL there is no part $1" >&2; exit 1 ;;
esac
close_app

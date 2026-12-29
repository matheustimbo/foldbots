#!/usr/bin/env bash
# The Mac app to try, which brings itself up to date: each commit of main whose CI passed is built on this Mac and put at
# ~/Applications/FoldBots.app. docs/flutter-app.md says how it is for the owner.
#
#   apps/app/tool/mac_follow.sh on      from a checkout, one time. After it the command is foldbots-mac
#   foldbots-mac status                 what is installed, what waits, and what went wrong
#   foldbots-mac now                    looks for news at once, and tries again what failed
#   foldbots-mac back                   puts the app of before back
#   foldbots-mac off
#
# tool/mac_trial.sh does all of the building, signing, checking and replacing. This says when, and of which commit.
#
# launchd runs `tick` each minute, and never two at once: that is what keeps two builds apart. So `tick` alone changes what
# is in ~/.foldbots-mac, and the commands ask it with a file. That also makes them work over ssh, where nothing can sign.
#
# It may be killed at any point: a laptop loses power. So each file of the state is written whole or not at all, and says
# what is there, never what is being done. Which app is where is told by the hash of its signature.
set -euo pipefail
umask 077

address="https://github.com/matheustimbo/foldbots.git"
runs_of_ci="https://api.github.com/repos/matheustimbo/foldbots/actions/workflows/ci.yml/runs?branch=main&event=push&status=success&per_page=10&exclude_pull_requests=true"
label=dev.foldbots.mac-follow
job="gui/$(id -u)/$label"
plist="$HOME/Library/LaunchAgents/$label.plist"
link="$HOME/.local/bin/foldbots-mac"
app="$HOME/Applications/FoldBots.app"
beside="$HOME/Applications/FoldBots new.app"

# What is in here:
#   mac_follow.sh   the copy of this script that launchd runs
#   clone/          the checkout that it builds in
#   installed       <commit> <hash> <new|back>: the app that this put there. `back`: the owner asked for it
#   staged          <commit> <hash> <new|back>: the app that waits beside it
#   seen            the newest commit that needs nothing more: it was built, or its app is the same
#   failed          <commit> <times> <when>
#   previous/       the app of before, and its commit. keeping/ is the same, of a swap that is not done yet
#   request, asked  what a command wants, and the same once `tick` took it. said: what it is told. answered: which is done
#   tip, looked, reached, waits, short, failed.log, log
home="$HOME/.foldbots-mac"
clone="$home/clone"

stop() { printf 'FAIL %s\n' "$@" >&2; exit 1; }

# --- The state

put() {
  printf '%s\n' "$2" >"$home/$1.tmp"
  mv -f "$home/$1.tmp" "$home/$1"
}
# get <file> <pattern>: its line, or nothing when it is not there or is not as it has to be.
get() {
  local line=
  [ ! -f "$home/$1" ] || IFS= read -r line <"$home/$1" || true
  [[ ! "$line" =~ ^($2)$ ]] || printf '%s\n' "$line"
}
commit='[0-9a-f]{40}'
number='[0-9]{1,12}'
# A `-` is the commit of an app that somebody put there by hand.
get_app() { get "$1" "($commit|-) $commit (new|back)"; }
now() { date +%s; }

# Nothing, when there is no app or nobody signed it.
hash_of() { codesign -dvvv "$1" 2>&1 | sed -n 's/^CDHash=//p' | head -n 1 || true; }
# The programs that have one of the two apps open. mac_trial.sh asks again, and has the last word.
open_apps() { lsof -t -- "$app/Contents/MacOS/FoldBots" "$beside/Contents/MacOS/FoldBots" 2>/dev/null || true; }
subject_of() { git_clone log -1 --format=%s "$1" 2>/dev/null | tr -d '[:cntrl:]' || true; }
name_of() {
  if [ "$1" = - ]; then echo "one that was put there by hand"; else echo "$(cut -c1-7 <<<"$1") $(subject_of "$1")"; fi
}

# --- What it says

# To the log, and to the command that asked.
say() {
  printf '%s %s\n' "$(date '+%F %T')" "$*" >>"$home/log"
  [ -z "${asked_id-}" ] || printf '%s\n' "$*" >>"$home/said"
}
# Why nothing happens. It is said when it changes, and not at each look.
wait_for() {
  if [ "$(get waits '.*')" != "$1" ] || [ -n "${asked_id-}" ]; then say "$1"; fi
  put waits "$1"
}
notify() {
  osascript -e 'on run argv' -e 'display notification (item 1 of argv) with title "FoldBots"' -e 'end run' "$1" >/dev/null 2>&1 || true
}

# --- Failures: said one time for each commit, and tried three times, an hour apart

may_try() {
  local failed_commit times at
  read -r failed_commit times at <<<"$(get failed "($commit|-) $number $number")" || true
  [ "$failed_commit" = "$1" ] && [ -z "$asked" ] || return 0
  if [ "$times" -ge 3 ]; then
    wait_for "$(cut -c1-7 <<<"$1") failed $times times. It waits for a newer commit, or for: foldbots-mac now"
    return 1
  fi
  [ $(($(now) - at)) -ge 3600 ] || [ "$at" -gt "$(now)" ]
}
# failure <commit> <what went wrong> [<the log that says more>]
failure() {
  local failed_commit times at
  read -r failed_commit times at <<<"$(get failed "($commit|-) $number $number")" || true
  [ "$failed_commit" = "$1" ] || times=0
  put failed "$1 $((times + 1)) $(now)"
  # A copy, for the next run begins that log anew.
  rm -f "$home/failed.log"
  [ ! -f "${3-}" ] || cp "$3" "$home/failed.log"
  wait_for "$(cut -c1-7 <<<"$1") failed: $2"
  [ "$times" -gt 0 ] || notify "An update of the app failed, and the one that works stays. To see why: foldbots-mac status"
}

# --- What may take long, and is to end when this is told to

long=
# run_long <file for what it says> <command...>, in a process group of its own.
run_long() {
  local to="$1" code=0
  shift
  set -m
  "$@" >"$to" 2>&1 </dev/null &
  long=$!
  set +m
  wait "$long" || code=$?
  long=
  return "$code"
}
# mac_trial.sh gives its lock back and puts right what it moved, when a signal and not a kill ends it.
end_long() {
  trap '' TERM INT HUP
  if [ -n "$long" ]; then
    kill -TERM -- "-$long" 2>/dev/null || true
    wait "$long" 2>/dev/null || true
  fi
  exit 143
}

trial_log="$HOME/Library/Logs/FoldBots/mac_trial.log"
# trial <--beside|--swap>. Its status 75 says that it is only not now. $why: the line that says what is wrong.
trial() {
  local code=0
  run_long "$home/trial.tmp" "$clone/apps/app/tool/mac_trial.sh" "$1" || code=$?
  cat "$home/trial.tmp" >>"$home/log"
  why="$(sed -n 's/^FAIL //p' "$home/trial.tmp" | head -n 1)"
  why="${why:-mac_trial.sh ended with $code}"
  return "$code"
}

# --- The clone

# Nothing of the owner's git settings: no login, no other address, no hook. A server that says nothing for a minute is not there.
git_plain() {
  GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 \
    git -c http.lowSpeedLimit=1 -c http.lowSpeedTime=60 "$@"
}
git_clone() { git_plain -C "$clone" "$@"; }

ready_clone() {
  if [ ! -d "$clone" ]; then
    rm -rf "$home/clone.new"
    git_plain clone --quiet --no-checkout --no-tags --single-branch --branch main "$address" "$home/clone.new" || return 1
    mv "$home/clone.new" "$clone"
  fi
  # Only this uses the clone, so a lock in it is of one that was killed.
  find "$clone/.git" -name '*.lock' -type f -delete
}
check_out() {
  git_clone checkout --quiet --force --detach "$1" && git_clone reset --quiet --hard && git_clone clean -fdq
}

# The script of the commit that was just dealt with takes the place of this one. It is a rename: who runs keeps the old file.
renew_self() {
  git_clone show "$1:apps/app/tool/mac_follow.sh" >"$home/mac_follow.sh.tmp" 2>/dev/null &&
    bash -n "$home/mac_follow.sh.tmp" 2>/dev/null || return 0
  chmod 700 "$home/mac_follow.sh.tmp"
  mv -f "$home/mac_follow.sh.tmp" "$home/mac_follow.sh"
}

# --- The app that waits

# A copy costs no room where the file system can share it.
copy_app() { cp -cRp "$1" "$2" 2>/dev/null || { rm -rf "$2" && ditto "$1" "$2"; }; }

# Makes the state say what is there. Sets staged_commit, staged_hash and staged_kind, empty when nothing waits.
settle() {
  read -r staged_commit staged_hash staged_kind <<<"$(get_app staged)" || true
  [ -n "$staged_commit" ] || return 0
  [ "$(hash_of "$beside")" != "$staged_hash" ] || return 0
  if [ "$(hash_of "$app")" = "$staged_hash" ]; then
    if [ -d "$home/keeping" ]; then
      rm -rf "$home/previous"
      mv "$home/keeping" "$home/previous"
    fi
    put installed "$staged_commit $staged_hash $staged_kind"
    rm -f "$home/failed"
    [ "$staged_kind" = back ] || renew_self "$staged_commit"
    wait_for "installed $(name_of "$staged_commit")"
  else
    say "what waited beside the app is not there any more"
  fi
  rm -f "$home/staged"
  staged_commit='' staged_kind=''
}

keep_app() {
  local at_commit at_hash hash from=-
  hash="$(hash_of "$app")"
  # With no app there, one that was killed between its moves has it, and it was kept before that.
  [ -n "$hash" ] && [ "$hash" != "$staged_hash" ] || return 0
  read -r at_commit at_hash _ <<<"$(get_app installed)" || true
  [ "$at_hash" != "$hash" ] || from="$at_commit"
  rm -rf "$home/keeping" && mkdir "$home/keeping" && copy_app "$app" "$home/keeping/FoldBots.app" && put keeping/commit "$from"
}

swap() {
  local code=0 from
  settle
  [ -n "$staged_commit" ] || return 0
  if [ -n "$(open_apps)" ]; then
    wait_for "$(name_of "$staged_commit") waits until you quit the app"
    return 0
  fi
  may_try "$staged_commit" || return 0
  # The script that does it is of a commit whose CI passed, also when the clone was just made.
  from="$staged_commit"
  [ "$staged_kind" = new ] || from="$(get seen "$commit")"
  [ -n "$from" ] && ready_clone && check_out "$from" && keep_app || { failure "$staged_commit" "it could not get ready to replace the app"; return 0; }
  trial --swap || code=$?
  case "$code" in
    0) settle ;;
    75) wait_for "$(name_of "$staged_commit") waits: $why" ;;
    *) failure "$staged_commit" "$why" "$trial_log" ;;
  esac
}

# The app of before goes the same way as a new one. The commits that were seen stay so, and are not built again.
stage_previous() {
  local from hash
  from="$(get previous/commit "$commit|-")"
  hash="$(hash_of "$home/previous/FoldBots.app")"
  [ -n "$from" ] && [ -n "$hash" ] || { say "there is no app of before"; return 0; }
  [ "$hash" != "$(hash_of "$app")" ] || { say "the app of before is the one that is there"; return 0; }
  if [ -e "$beside" ] || [ -L "$beside" ]; then
    if [ -L "$beside" ] || ! codesign -dv "$beside" 2>&1 | grep -qx 'Identifier=dev.foldbots.app' || [ -n "$(lsof -t -- "$beside/Contents/MacOS/FoldBots" 2>/dev/null || true)" ]; then
      say "$beside is open, or is not a FoldBots. Quit it or move it away, and ask again"
      return 0
    fi
    rm -rf "$beside"
  fi
  rm -rf "$home/back.tmp"
  copy_app "$home/previous/FoldBots.app" "$home/back.tmp"
  mv "$home/back.tmp" "$beside"
  put staged "$from $hash back"
}

# --- The news

same_app() {
  local paths
  paths="$(git_clone diff --no-renames --name-only "$1" "$2")" || return 1
  [ -n "$paths" ] || return 0
  git_clone show "$2:scripts/ci-areas.sh" >"$home/areas.tmp" 2>/dev/null || return 1
  bash "$home/areas.tmp" <<<"$paths" 2>/dev/null | grep -qx mac=false
}

# Sets base: the commit that a new one is compared with. With none, the app is built whatever changed.
find_base() {
  local at_commit at_hash kind
  base="$(get seen "$commit")"
  floor="$base"
  [ "$asked" = now ] || return 0
  # The owner wants the newest one there, whatever was put back or put there by hand.
  read -r at_commit at_hash kind <<<"$(get_app installed)" || true
  floor="$(grep -xE "$commit" <<<"$at_commit" || true)"
  if [ -n "$staged_commit" ] && [ "$staged_kind" = new ]; then
    base="$staged_commit"
  elif [ -z "$staged_commit" ] && [ "$kind" = new ] && [ "$at_hash" = "$(hash_of "$app")" ]; then
    base="$floor"
  else
    base=
  fi
}

look() {
  local tip target base floor
  put looked "$(now)"
  tip="$(git_plain ls-remote "$address" refs/heads/main 2>/dev/null | cut -f1)" || tip=
  [[ "$tip" =~ ^$commit$ ]] || { [ "$asked" != now ] || say "GitHub was not reached. It is tried again by itself"; return 0; }
  find_base
  if [ "$tip" != "$base" ] || [ ! -d "$clone" ]; then
    ready_clone || { [ "$asked" != now ] || say "GitHub was not reached. It is tried again by itself"; return 0; }
    git_clone fetch --quiet --no-tags "$address" +refs/heads/main:refs/remotes/origin/main ||
      { wait_for "git could not fetch main. If that stays: rm -r $clone"; return 0; }
    target="$(curl -q -fsS --proto =https --max-time 30 "$runs_of_ci" 2>/dev/null |
      jq -r '[.workflow_runs[] | select(.event == "push" and .head_branch == "main" and .status == "completed" and .conclusion == "success")][0].head_sha // "none"' 2>/dev/null)" ||
      { [ "$asked" != now ] || say "GitHub did not say which commits passed. It is tried again by itself"; return 0; }
  else
    target="$tip"
  fi
  put tip "$tip"
  put reached "$(now)"

  [ "$target" != none ] || { wait_for "no commit of main has passed CI"; return 0; }
  [[ "$target" =~ ^$commit$ ]] && git_clone merge-base --is-ancestor "$target" refs/remotes/origin/main 2>/dev/null ||
    { wait_for "GitHub named a commit that is not in main. It was not built"; return 0; }
  if [ "$target" = "$base" ] || { [ -n "$floor" ] && [ "$target" != "$floor" ] && git_clone merge-base --is-ancestor "$target" "$floor"; }; then
    if [ "$tip" != "$target" ]; then
      wait_for "CI has not passed on what is newer than $(cut -c1-7 <<<"${base:-$floor}")"
    elif [ -z "$staged_commit" ]; then
      wait_for "nothing is newer than $(name_of "$target")"
    fi
    return 0
  fi
  [ -z "$floor" ] || git_clone merge-base --is-ancestor "$floor" "$target" ||
    { wait_for "main does not have the commit of this app any more. Nothing is built"; return 0; }

  if [ -n "$base" ] && same_app "$base" "$target"; then
    put seen "$target"
    renew_self "$target"
    wait_for "the app is the same at $(name_of "$target")"
    return 0
  fi
  build "$target"
}

build() {
  local target="$1" code=0 free pinned hash
  may_try "$target" || return 0
  free="$(df -Pk "$home" | awk 'NR == 2 { print $4 }')"
  if [ "$free" -lt $((10 * 1024 * 1024)) ]; then
    wait_for "the disk has less than 10 GB free, which a build needs"
    [ -e "$home/short" ] || notify "The app is not updated: the disk has less than 10 GB free."
    put short yes
    return 0
  fi
  rm -f "$home/short"

  wait_for "building $(name_of "$target")"
  check_out "$target" || { failure "$target" "git could not check it out"; return 0; }
  if ! bash -e "$clone/apps/app/tool/flutter.sh" >/dev/null 2>&1; then
    pinned="$(sed -n 's/.*"flutter": *"\([0-9A-Za-z.+-]*\)".*/\1/p' "$clone/.fvmrc")"
    say "installing Flutter $pinned"
    run_long "$home/trial.tmp" fvm install "$pinned" --setup ||
      { failure "$target" "fvm could not install Flutter $pinned" "$home/trial.tmp"; return 0; }
  fi
  trial --beside || code=$?
  case "$code" in
    0) ;;
    75) wait_for "$(name_of "$target") is not built yet: $why"; return 0 ;;
    *) failure "$target" "$why" "$trial_log"; return 0 ;;
  esac
  hash="$(hash_of "$beside")"
  [[ "$hash" =~ ^$commit$ ]] || { failure "$target" "the build has no signature to know it by"; return 0; }
  put staged "$target $hash new"
  put seen "$target"
  rm -f "$home/failed"
}

# --- What launchd runs

end_tick() {
  local code=$?
  trap - EXIT
  if [ -n "$asked_id" ]; then
    [ -n "$tick_done" ] || say "it ended before it was done ($code). $home/log says more"
    rm -f "$home/asked"
    put answered "$asked_id"
  fi
  exit "$code"
}

tick() {
  local looked pid
  [ "${FOLDBOTS_MAC_TICK-}" = "$label" ] || stop "only launchd runs this. To look for news: foldbots-mac now"
  cd "$home"
  if [ "$(wc -c <"$home/log" 2>/dev/null || echo 0)" -gt 200000 ]; then
    tail -n 500 "$home/log" >"$home/log.tmp"
    mv -f "$home/log.tmp" "$home/log"
  fi
  exec >>"$home/log" 2>&1 </dev/null

  # A request that was taken by one that was killed is still there.
  asked='' asked_id='' tick_done=''
  [ ! -e "$home/request" ] || mv -f "$home/request" "$home/asked"
  read -r asked asked_id <<<"$(get asked "(now|back) $number-$number")" || true
  [ -z "$asked_id" ] || printf '%s\n' "$asked_id" >"$home/said"
  trap end_tick EXIT
  trap end_long TERM INT HUP

  # Of `now` the newest is looked for first, so that one app is replaced and not two.
  case "$asked" in
    now) settle ;;
    back) stage_previous; swap ;;
    *) swap ;;
  esac
  looked="$(get looked "$number")"
  looked="${looked:-0}"
  if [ "$asked" = now ] || { [ -z "$asked" ] && { [ $(($(now) - looked)) -ge 300 ] || [ "$looked" -gt "$(now)" ]; }; }; then
    look
    swap
  fi
  tick_done=yes
  if [ -n "$asked_id" ]; then
    rm -f "$home/asked"
    put answered "$asked_id"
    asked='' asked_id=''
  fi

  # Who quits the app to have the new one opens it again at once, and does not wait for the next minute.
  [ -n "$staged_commit" ] || return 0
  pid="$(open_apps | head -n 1)"
  [ -n "$pid" ] || return 0
  for _ in $(seq 50); do
    [ ! -e "$home/request" ] || return 0
    if ! kill -0 "$pid" 2>/dev/null; then
      swap
      return 0
    fi
    sleep 1
  done
}

# --- What the owner types

is_on() { launchctl print "$job" >/dev/null 2>&1; }
# launchd may take a while to end a build.
take_down() {
  launchctl bootout "$job" >/dev/null 2>&1 || true
  for _ in $(seq 30); do
    is_on || return 0
    sleep 1
  done
  stop "launchd did not stop it"
}

id="$(now)-$$"
# Has launchd run `tick` for the request that is there, and says what it says, until it is done.
follow() {
  local shown=1 lines last=
  launchctl kickstart "$job" >/dev/null 2>&1 || true
  echo "asked. Ctrl-C stops only this from waiting for the answer"
  while :; do
    if [ "$(head -n 1 "$home/said" 2>/dev/null)" = "$id" ]; then
      lines="$(wc -l <"$home/said")"
      if [ "$lines" -gt "$shown" ]; then
        sed -n "$((shown + 1)),${lines// /}p" "$home/said"
        shown="$lines"
      fi
    fi
    # `answered` comes after the last line, so what is said is looked at one more time.
    [ -z "$last" ] || return 0
    if [ "$(get answered "$number-$number")" = "$id" ]; then last=yes; continue; fi
    is_on || stop "it was turned off meanwhile"
    sleep 1
  done
}

turn_on() {
  [ "$(uname)" = Darwin ] || stop "this is for a Mac"
  case "$HOME" in *[\<\>\&]*) stop "the path of your home has a character that a LaunchAgent's file does not take" ;; esac
  command -v jq >/dev/null || stop "jq is needed: brew install jq"
  if [ -L "$home" ] || { [ -e "$home" ] && [ ! -f "$home/mac_follow.sh" ] && [ -n "$(ls -A "$home")" ]; }; then
    stop "$home is there and is not of this. Move it away and run this again"
  fi
  if [ -e "$link" ] || [ -L "$link" ]; then
    [ "$(readlink "$link" || true)" = "$home/mac_follow.sh" ] || stop "$link is there and is not of this. Move it away and run this again"
  fi
  mkdir -p "$home" "$(dirname "$link")" "$(dirname "$plist")"
  chmod 700 "$home"
  if [ ! "${BASH_SOURCE[0]}" -ef "$home/mac_follow.sh" ]; then
    cp "${BASH_SOURCE[0]}" "$home/on.tmp"
    chmod 700 "$home/on.tmp"
    mv -f "$home/on.tmp" "$home/mac_follow.sh"
  fi
  ln -sfn "$home/mac_follow.sh" "$link"
  cat >"$home/plist.tmp" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>Label</key><string>$label</string>
  <key>ProgramArguments</key>
  <array><string>/bin/bash</string><string>$home/mac_follow.sh</string><string>tick</string></array>
  <key>EnvironmentVariables</key>
  <dict>
    <key>FOLDBOTS_MAC_TICK</key><string>$label</string>
    <key>PATH</key><string>/usr/bin:/bin:/usr/sbin:/sbin:/opt/homebrew/bin:/usr/local/bin</string>
  </dict>
  <key>RunAtLoad</key><true/>
  <key>StartInterval</key><integer>60</integer>
  <key>ProcessType</key><string>Background</string>
  <key>Nice</key><integer>10</integer>
  <key>LowPriorityIO</key><true/>
</dict>
</plist>
PLIST
  # Before launchd begins, so that its first run is the answer.
  put request "now $id"
  # One that is on goes on: it may be in the middle of a build.
  if ! is_on || ! cmp -s "$home/plist.tmp" "$plist"; then
    take_down
    mv -f "$home/plist.tmp" "$plist"
    launchctl bootstrap "gui/$(id -u)" "$plist" || stop "launchd did not take it. Is somebody signed in at this Mac's screen?"
  fi
  rm -f "$home/plist.tmp"
  echo "on. The command is $link. The first build takes some minutes"
  follow
}

turn_off() {
  take_down
  rm -f "$plist"
  [ "$(readlink "$link" 2>/dev/null || true)" != "$home/mac_follow.sh" ] || rm -f "$link"
  echo "off. The app stays as it is, with its login."
  echo "To delete what this kept, with the app of before: rm -r $home"
  [ ! -e "$beside" ] || echo "To delete the app that waited: rm -r '$beside'"
}

ago() {
  local minutes
  [ -n "$1" ] || { echo never; return; }
  minutes=$((($(now) - $1) / 60))
  if [ "$minutes" -lt 120 ]; then echo "$minutes min ago"; else echo "$((minutes / 60)) h ago"; fi
}

status() {
  local at_commit at_hash kind seen looked reached failed_commit times at tip
  if is_on; then echo "on"; else echo "off"; fi
  [ -d "$home" ] || return 0
  read -r at_commit at_hash kind <<<"$(get_app installed)" || true
  seen="$(get seen "$commit")"
  if [ -z "$at_commit" ]; then
    echo "installed: nothing yet"
  else
    echo "installed: $(name_of "$at_commit")"
    [ "$at_hash" = "$(hash_of "$app")" ] || echo "           the app that is there now is another one, put there by hand. It stays until the next new commit"
    if [ "$kind" = back ]; then
      echo "           you put it back. It stays until a commit after $(cut -c1-7 <<<"$seen"), or: foldbots-mac now"
    elif [ -n "$seen" ] && [ "$seen" != "$at_commit" ] && [ ! -e "$home/staged" ]; then
      echo "           the app is the same at $(name_of "$seen")"
    fi
  fi
  read -r at_commit at_hash kind <<<"$(get_app staged)" || true
  [ -z "$at_commit" ] || echo "ready:     $(name_of "$at_commit")"
  tip="$(get tip "$commit")"
  [ -z "$tip" ] || echo "main:      $(name_of "$tip")"
  echo "now:       $(get waits '.*')"
  looked="$(get looked "$number")" reached="$(get reached "$number")"
  echo "looked:    $(ago "$looked")"
  [ "${looked:-0}" -le "${reached:-0}" ] || echo "           GitHub did not answer. It last did: $(ago "$reached")"
  read -r failed_commit times at <<<"$(get failed "($commit|-) $number $number")" || true
  if [ -n "$failed_commit" ]; then
    echo "failed:    $(name_of "$failed_commit"), $times times, last $(ago "$at")"
    [ ! -e "$home/failed.log" ] || echo "           $home/failed.log says why, with names and ids of yours: read it before you show it"
  fi
  echo "log:       $home/log"
}

# All of it is read before any of it runs: bash reads a script as it goes.
main() {
  [ "$#" = 1 ] || set -- help
  case "$1" in
    on) turn_on ;;
    off) turn_off ;;
    now | back)
      is_on || stop "it is off. Turn it on with: apps/app/tool/mac_follow.sh on"
      put request "$1 $id"
      follow
      ;;
    status) status ;;
    tick) tick ;;
    *) stop "it takes one of: on, off, now, status, back" ;;
  esac
}
main "$@"
exit

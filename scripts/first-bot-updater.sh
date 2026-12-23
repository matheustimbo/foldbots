# shellcheck shell=bash
# shellcheck disable=SC2154,SC2034,SC2329 # What this and the two other files set and call for each other.
# The part of scripts/first-bot.sh that brings an update when a file asks for it. docs/update-files.md is
# the promise it keeps to the central service: `asked`, which the service writes, and `state`.
#
# `start` runs the updater beside the three pieces. It waits for an order, and does each in a process of its
# own, which takes the test's lock like a command that is typed. So there is one update at a time, wherever it
# was asked for, and all go through the same steps. The updater goes on meanwhile: it answers other orders,
# and when an update is killed it puts right what that left.
#
# Nothing of `asked` ever gets into a command. It is compared, and what is brought is the commit in `state`.

# --- The state --------------------------------------------------------------------------------------

KEYS="phase since order answer running running_commit running_made looked look_failed offer offer_made
  change1 change2 change3 more_changes needs_computer failures last_offer last_result last_problem last_at"
NO_OFFER=(offer= offer_made= change1= change2= change3= more_changes= needs_computer= failures=)
NO_LAST=(last_offer= last_result= last_problem= last_at=)

# As it was last read or written here.
declare -A state=([phase]=idle [order]=0)

# An instant as the client contract writes it: $1, in seconds, or now.
stamp() { TZ=UTC printf '%(%Y-%m-%dT%H:%M:%SZ)T' "${1:--1}"; }

read_state() {
  local line
  state=([phase]=idle [order]=0)
  [ -f "$updates/state" ] || return 0
  while IFS= read -r line; do
    [ -z "${line%%=*}" ] || state["${line%%=*}"]="${line#*=}"
  done <"$updates/state"
}

# Changes the state by the `key=value` given, whole or not at all. An empty value takes the line away. A new
# phase begins now, and what runs is looked at each time. It never fails: a disk that is full ends no update.
note_state() {
  mkdir -p "$updates"
  (
    exec 7>>"$updates/state.lock"
    flock 7
    read_state
    was="${state[phase]}"
    note_running
    for pair in "$@"; do
      [ "${pair%%=*}" != phase ] || state[since]="$(stamp)"
      state["${pair%%=*}"]="${pair#*=}"
    done
    [ -n "${state[since]-}" ] || state[since]="$(stamp)"
    {
      echo format=1
      for key in $KEYS; do [ -z "${state[$key]-}" ] || printf '%s=%s\n' "$key" "${state[$key]}"; done
    } >"$updates/state.new" && sync -- "$updates/state.new" && mv -fT -- "$updates/state.new" "$updates/state"
  ) || true
  read_state
}

# Which version runs. When it is another one by a way that is no update, what was offered and how the last
# update ended were said of the one from before.
note_running() {
  local now commit made pair
  now="$(current read 2>/dev/null)" || return 0
  use_version "$now"
  commit="$(fact commit)" made="$(fact made)"
  if [ "$was" = idle ] && [ "$now $commit" != "${state[running]-} ${state[running_commit]-}" ]; then
    for pair in "${NO_OFFER[@]}" "${NO_LAST[@]}"; do state["${pair%=}"]=; done
  fi
  state[running]="$now" state[running_commit]="$commit" state[running_made]="$made"
}

# How an update ended: `updated`, `failed` and why, or `wentBack`. The third time that one ends badly, the
# offer needs the computer.
update_ended() {
  local needs="${state[needs_computer]-}" failures="${state[failures]:-0}"
  local last=(last_offer="${state[offer]-}" last_result="$1" last_problem="${2-}" last_at="$(stamp)")
  if [ "$1" = updated ]; then
    note_state phase=idle "${NO_OFFER[@]}" "${last[@]}"
    return
  fi
  failures=$((failures + 1))
  [ -n "$needs" ] || [ "$failures" -lt 3 ] || needs=failedThreeTimes
  case "${2-}" in historyChanged) needs=historyChanged ;; needsComputer) needs=needsAnswer ;; esac
  note_state phase=idle failures="$failures" needs_computer="$needs" "${last[@]}"
}

# Writes down commit $1 as what is offered, and that the look for it ended. $2 is `historyChanged` when the followed
# branch does not lead to it. What is known of a commit that was offered before stays.
note_offer() {
  local needs="${2-}" failures='' more line new=()
  if [ "${state[offer]-}" = "$1" ]; then
    failures="${state[failures]-}"
    [ -n "$needs" ] || [ "${state[needs_computer]-}" != needsAnswer ] || needs=needsAnswer
    [ -n "$needs" ] || [ "${failures:-0}" -lt 3 ] || needs=failedThreeTimes
  fi
  while IFS= read -r line; do new+=("$line"); done < <(news "$(fact commit)" "$1")
  more=$((${#new[@]} > 3 ? ${#new[@]} - 3 : 0))
  note_state phase=idle looked="$(stamp)" look_failed= offer="$1" \
    offer_made="$(stamp "$(in_source show -s --format=%ct "$1")")" \
    change1="${new[0]-}" change2="${new[1]-}" change3="${new[2]-}" more_changes="$((more > 999 ? 999 : more))" \
    needs_computer="$needs" failures="$failures"
}

# --- What changed ---------------------------------------------------------------------------------------

CHANGES=apps/web/changes.pt-BR.json

# The sentences that commit $2 has and commit $1 has not, a line each.
news() { sentences "$2" | awk '!seen[$0]++' | { grep -vxF -f <(sentences "$1") || true; }; }

# The sentences of commit $1, a line each. Nothing at all when its file breaks a rule of docs/update-files.md:
# it is a file that somebody wrote, and it is only read.
sentences() {
  local size text part sentence='' inside='' closed='' list=() blank=$'[ \t\n\r]*'
  [ -n "$1" ] && size="$(in_source cat-file -s "$1:$CHANGES" 2>/dev/null)" && [ "$size" -le 65536 ] || return 0
  text="$(in_source cat-file blob "$1:$CHANGES" 2>/dev/null | iconv -f UTF-8 -t UTF-8 2>/dev/null)" || return 0
  # From one quote to the next. What is outside a string is a bracket or a comma.
  while [ -z "$closed" ]; do
    IFS= read -r -d '"' part || closed=yes
    if [ -z "$inside" ]; then
      if [ -n "$closed" ]; then
        [[ "$part" =~ ^$blank\]$blank$ && "${#list[@]}" -gt 0 ]] || return 0
      elif [ "${#list[@]}" = 0 ]; then
        [[ "$part" =~ ^$blank\[$blank$ ]] || return 0
      else
        [[ "$part" =~ ^$blank,$blank$ ]] || return 0
      fi
      inside=yes sentence=
      continue
    fi
    [ -z "$closed" ] || return 0
    sentence+="$part"
    # A quote after an odd number of backslashes is one of the sentence.
    if [[ "$part" =~ (^|[^\\])(\\\\)*\\$ ]]; then
      sentence+='"'
      continue
    fi
    is_sentence || return 0
    list+=("$sentence")
    inside=
  done < <(printf %s "$text")
  printf '%s\n' "${list[@]}"
}

# Whether $sentence, as the file has it, is one that may be shown. It is as it reads afterwards.
is_sentence() {
  local pairs="${sentence//\\\\/}" hold=$'\x01'
  [[ "$sentence" != *[[:cntrl:]]* ]] || return 1
  # No escape but the two.
  [[ "${pairs//\\\"/}" != *\\* ]] || return 1
  sentence="${sentence//\\\\/$hold}"
  sentence="${sentence//\\\"/\"}"
  sentence="${sentence//$hold/\\}"
  [ "${#sentence}" -ge 1 ] && [ "${#sentence}" -le 200 ] || return 1
  [[ "$sentence" != [[:space:]]* && "$sentence" != *[[:space:]] ]] || return 1
  [[ "$sentence" != *://* && "${sentence,,}" != *www.* ]] || return 1
  ! [[ "$sentence" =~ (^|[^[:alnum:]])/ ]]
}

# --- What a killed update left -----------------------------------------------------------------------

# For whoever has the lock: an update that the state speaks of is one that nobody works on. If the change
# began, everything runs again before this says how it ended.
settle() {
  read_state
  case "${state[phase]}" in
    idle) ;;
    looking) note_state phase=idle looked="$(stamp)" look_failed=yes ;;
    fetching | building) update_ended failed interrupted ;;
    *)
      now_uses
      if [ -z "${state[offer]-}" ]; then
        note_state phase=idle
      elif [ "$(fact commit)" = "${state[offer]}" ]; then
        update_ended updated
      else
        update_ended wentBack
      fi
      ;;
  esac
}

# The same, and brings up what `current` names if the change was cut off. It fails if nothing starts.
mend() {
  read_state
  now_uses
  if [ "${state[phase]}" = changing ] || on_trial; then
    # A page's service that cannot go on ends right after it listened.
    if all_run && { ! on_trial || { sleep 1; all_run; }; }; then
      it_ran
      rm -f -- "$updates/trial"
      # That of the version that runs may never have started.
      has_updater || start_updater
    else
      say "The last update was cut off while it changed the version. Starting version $version..."
      { heed stop_all && bring_up; } || return 1
    fi
  fi
  settle
  now_uses
}

# --- The updater ------------------------------------------------------------------------------------

# Starts the updater of the version in use, in place of the one there is. It gets an empty folder as its home,
# the system's search path, the folder of mise, and what this test is. Everything runs without it, so when it
# does not start this only says so.
start_updater() {
  local mise
  mkdir -p "$updates/home"
  mise="$(known mise)"
  stop_piece updater
  mark="$UPDATER" launch updater HOME="$updates/home" PATH="${mise:+$(dirname -- "$mise"):}/usr/bin:/bin" \
    FOLDBOTS_TEST="$folder" FOLDBOTS_TEST_HOME="$home" ${FOLDBOTS_TEST_HOLD:+FOLDBOTS_TEST_HOLD="$FOLDBOTS_TEST_HOLD"} \
    ${FOLDBOTS_TEST_KEEP:+FOLDBOTS_TEST_KEEP="$FOLDBOTS_TEST_KEEP"} "$BASH" "$(script_of "$version")" updater
  { within 20 told_or_ended updater '^The updater waits' && ! ended updater; } ||
    say "The updater did not start, so the app cannot bring an update. Everything else runs. Why is in $folder/logs/updater.log" >&2
}

# Whether the updater of the version in use runs, and not that of another.
has_updater() {
  local pid
  pid="$(piece_pid updater)" && grep -qzxF -e "$(script_of "$version")" "/proc/$pid/cmdline" 2>/dev/null
}

# How long the version that runs has to run before those from before the last go, in seconds. And how long the
# updater waits before it tries again to start what did not start: nobody may be there to do it.
KEEP="${FOLDBOTS_TEST_KEEP:-600}"
AGAIN="${FOLDBOTS_TEST_KEEP:-300}"

# The process that does something for the updater and what that is, and the order that waits: its number, its
# word, and the commit it names.
worker='' doing='' number='' word='' wanted=''

hand_to() {
  doing="$1"
  "$1" &
  worker=$!
}

updater() {
  local me nap rests=0 swept='' touched=0 running
  need_set_up
  running="$version"
  exec {nap}<> <(:)
  note_state
  say "The updater waits for orders."
  while :; do
    # A second, with no process for it.
    read -r -t 1 -u "$nap" || true
    # Another one took its place, or `clean` deleted the folder.
    [ -f "$marker" ] || exit 0
    me=
    { read -r me <"$folder/pids/updater"; } 2>/dev/null || true
    [ -z "$me" ] || [ "$me" = "$$" ] || exit 0
    if [ $((SECONDS - touched)) -ge 10 ]; then
      touched="$SECONDS"
      touch -c -- "$updates/state" || true
    fi
    if [ -n "$worker" ] && ! kill -0 "$worker" 2>/dev/null; then
      if wait "$worker"; then
        [ "$doing" != sweep ] || swept=yes
      elif [ "$?" = "$NOTHING_STARTS" ]; then
        rests=$((SECONDS + AGAIN))
      fi
      worker=
    fi
    read_state
    if [ "${state[phase]}" = idle ]; then
      rests=0
      # A `back` can lead to a version that has no updater to take this one's place.
      [ "$touched" != "$SECONDS" ] || [ -n "$worker" ] || [ "$(current read 2>/dev/null)" = "$running" ] || exit 0
    elif [ -z "$worker" ] && [ "$SECONDS" -ge "$rests" ] && { ! locked || ! somebody_works; }; then
      hand_to put_right
      continue
    fi
    if read_order; then answer_order; fi
    if [ -z "$worker$swept" ] && [ "$SECONDS" -ge "$KEEP" ] && [ "${state[phase]}" = idle ] && ! locked; then hand_to sweep; fi
  done
}

# The order in `asked`, if it is one: a plain file of this user that nobody else can open, of the one shape,
# and with a number that had no answer yet. Anything else is as if it were not there.
ASKED=$'^format=1\nnumber=([1-9][0-9]{0,17})\nword=(look\n|(start|leave)\noffer=([0-9a-f]{40,64})\n)$'
read_order() {
  local file="$updates/asked" text='' about
  [ -f "$file" ] && [ ! -L "$file" ] || return 1
  { IFS= read -r -N 257 text <"$file"; } 2>/dev/null || true
  [[ "$text" =~ $ASKED ]] || return 1
  number="${BASH_REMATCH[1]}" word="${BASH_REMATCH[3]:-look}" wanted="${BASH_REMATCH[4]}"
  [ "$number" -gt "${state[order]}" ] || return 1
  about="$(stat -c '%f %u %h %s' -- "$file" 2>/dev/null)" || return 1
  # 8180 is a plain file with mode 0600. A character that `read` drops still counts in the size.
  [ "$about" = "8180 $UID 1 ${#text}" ]
}

reply() { note_state order="$number" answer="$1"; }

# Answers the order in hand, or gives it to a process of its own. One that has no answer yet is here again a
# second later.
answer_order() {
  local what='' who=''
  case "$word/${state[phase]}" in
    */changing | */fetching | */building)
      if [ "$word" != leave ]; then
        reply updateOpen
      elif [ "$wanted" != "${state[offer]-}" ]; then
        reply offerGone
      elif [ "${state[phase]}" = changing ]; then
        reply tooLate
      else
        # Whoever brings it hears this, also one that was typed. If the change begins first, it goes on, and
        # the phase says so at the next look.
        read -r what who _ <"$folder/lock" || true
        if [ "$what" = update ] && holds_lock "$who"; then kill -USR1 "$who" 2>/dev/null || true; fi
      fi
      ;;
    leave/*)
      # An update that was asked for a moment ago can still begin.
      [ -z "$worker" ] || return 0
      if [ "$wanted" = "${state[offer]-}" ]; then reply taken; else reply offerGone; fi
      ;;
    *)
      [ -z "$worker" ] || return 0
      hand_to obey
      ;;
  esac
}

# What the updater's own processes do with the lock: they are like a command, asked for in the app.
as_command() {
  command="$1" for_app=app
  take_lock
  now_uses
  read_state
}

# Does the order in hand, `look` or `start`.
obey() {
  busy() {
    read_state
    case "${state[phase]}" in fetching | building | changing) reply updateOpen ;; *) reply busy ;; esac
    exit 0
  }
  if [ "$word" = look ]; then as_command look; else as_command update; fi
  trap 'called_off left' USR1
  trap 'called_off interrupted' TERM
  # Something was killed while this waited. After a change, another updater does the order.
  if [ "${state[phase]}" = changing ]; then mend && exit 0 || exit "$NOTHING_STARTS"; fi
  settle
  if [ "$word" = look ]; then
    if [ -n "${state[looked]-}" ] && [ "$(stamp $((EPOCHSECONDS - 60)))" \< "${state[looked]}" ] && ! [ "${state[looked]}" \> "$(stamp)" ]; then
      reply tooSoon
      exit 0
    fi
    look order="$number" answer=taken
    exit 0
  fi
  commit="${state[offer]-}"
  if [ "$wanted" != "$commit" ]; then
    reply offerGone
  elif [ -n "${state[needs_computer]-}" ]; then
    reply needsComputer
  else
    bring_offer
  fi
}

# Brings the commit that is offered, though a newer one may be there by now: it is the one the owner saw.
# It has to be on the followed branch still, since a version can be taken back.
bring_offer() {
  local room address branch
  address="$(known address)" branch="$(known branch)"
  note_state phase=fetching order="$number" answer=taken "${NO_LAST[@]}"
  : >"$folder/logs/update.log"
  heed fetch "$address" "$branch" || nothing_changed networkLost "The new version could not be fetched."
  step fetched
  { comes_after "$(fact commit)" "$commit" && comes_after "$commit" refs/remotes/new; } ||
    nothing_changed historyChanged "The versions at $address do not lead from the one that runs to ${commit:0:7} any more."
  room="$(lacks_room)"
  [ -z "$room" ] || nothing_changed noRoom "There is not enough room on the disk: $room MB more are needed."
  step checked
  date="$(in_source show -s --format=%cs "$commit")"
  drop_halves
  bring
}

# After an update that was killed, however far it was. What does not start now, or cannot be written down on a
# disk that is full, is tried again after a while, and not each second.
NOTHING_STARTS=3
put_right() {
  busy() { exit 0; }
  trap let_go TERM
  as_command start
  if mend; then
    [ "${state[phase]}" != idle ] || return 0
    say "How the update ended could not be written down. Is the disk full?"
    exit "$NOTHING_STARTS"
  fi
  say "Nothing starts after an update that was cut off. Why is in $folder/logs/update.log"
  exit "$NOTHING_STARTS"
}

# Deletes the versions that nothing leads to any more.
sweep() {
  busy() { exit 1; }
  as_command sweep
  drop_old
}

# --- What `status` says of it -------------------------------------------------------------------------

show_update() {
  read_state
  [ -z "${state[offer]-}" ] || say "There is a newer version, of ${state[offer_made]:0:10} (${state[offer]:0:7})."
  case "${state[needs_computer]-}" in
    failedThreeTimes) say "It failed three times, so the app does not bring it any more. Try it here: $ME update" ;;
    needsAnswer) say "It asks what only setup asks, so the app does not bring it. By hand: git pull, and then $ME stop, setup and start" ;;
    historyChanged) say "It does not come after the version that runs, so nothing was installed. If you do not know why, look at $(known address) before you go on. What to do: $ME update" ;;
  esac
  case "${state[last_result]-}" in
    failed) say "The last update, of ${state[last_at]}, failed and changed nothing (${state[last_problem]-}). Why is in $folder/logs/update.log" ;;
    wentBack) say "The last update, of ${state[last_at]}, did not come to its end, and the version from before runs again. Why is in $folder/logs/update.log" ;;
  esac
}

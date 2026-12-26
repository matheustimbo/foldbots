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

KEYS="phase since order answer running running_commit running_made run_at run_order looked look_failed
  offer offer_made change1 change2 change3 change4 change5 more_changes needs_computer failures
  last_offer last_result last_problem last_at last_run_at last_run_order left_at left_run_at left_run_order left_order"
NO_RUN=(run_at= run_order=)
NO_LOOK=(looked= look_failed=)
NO_OFFER=(offer= offer_made= change1= change2= change3= change4= change5= more_changes= needs_computer= failures=)
NO_LAST=(last_offer= last_result= last_problem= last_at= last_run_at= last_run_order=)
NO_LEFT=(left_at= left_run_at= left_run_order= left_order=)

# As it was last read or written here. The phase `lost` is in no file: it says that there is none, or one that
# is not whole, so nobody knows what was being done.
declare -A state=([phase]=lost [order]=0)

# An instant as the client contract writes it: $1, in seconds, or now.
stamp() { TZ=UTC printf '%(%Y-%m-%dT%H:%M:%SZ)T' "${1:--1}"; }

read_state() {
  local line whole=''
  state=()
  if [ -f "$updates/state" ]; then
    while IFS= read -r line; do
      [ "$line" != format=1 ] || whole=yes
      [ -z "${line%%=*}" ] || state["${line%%=*}"]="${line#*=}"
    done <"$updates/state"
  fi
  case "${state[phase]-}" in idle | looking | fetching | building | changing) ;; *) whole= ;; esac
  [[ "$whole${state[order]-}" =~ ^yes(0|[1-9][0-9]{0,17})$ ]] || state=([phase]=lost [order]=0)
}

# Changes the state by the `key=value` given, whole or not at all. An empty value takes the line away. A new
# phase begins now, and what runs is looked at each time. When it cannot be written, as on a disk that is
# full, the file stays as it was and this fails. Who goes on after that says so with `|| true`.
note_state() {
  local code=0
  mkdir -p "$updates" || return 1
  (
    exec 7>>"$updates/state.lock"
    flock 7
    read_state
    # What became of the order that is there now, nobody knows. It is not done again.
    if [ "${state[phase]}" = lost ] && read_order; then state[order]="$number" state[answer]=busy; fi
    note_running
    for pair in "$@"; do
      # Two can have the same order in hand. It gets one answer, and never one after that of a later order.
      [ "${pair%%=*}" != order ] || [ "${pair#*=}" -gt "${state[order]}" ] || exit 1
      [ "${pair%%=*}" != phase ] || state[since]="$(stamp)"
      state["${pair%%=*}"]="${pair#*=}"
    done
    [ "${state[phase]}" != lost ] || exit 1
    {
      printf 'format=1\n' &&
        for key in $KEYS; do [ -z "${state[$key]-}" ] || printf '%s=%s\n' "$key" "${state[$key]}" || exit 1; done
    } >"$updates/state.new" && sync -- "$updates/state.new" && mv -fT -- "$updates/state.new" "$updates/state"
  ) 2>/dev/null || code=1
  read_state
  return "$code"
}

# Which version runs. When it is another one by a way that is no update, what was offered and how the last
# update ended were said of the one from before.
note_running() {
  local now commit made pair
  # These two act on all that has the test's mark, whatever version it is of.
  case "$command" in stop | clean) return 0 ;; esac
  now="$(current 2>/dev/null)" || return 0
  use_version "$now"
  commit="$(fact commit)" made="$(fact made)"
  if [ -z "${state[run_at]-}" ] && [ "$now $commit" != "${state[running]-} ${state[running_commit]-}" ]; then
    for pair in "${NO_LOOK[@]}" "${NO_OFFER[@]}" "${NO_LAST[@]}" "${NO_LEFT[@]}"; do state["${pair%=}"]=; done
  fi
  [ -n "$made" ] || made="$(stamp "$(stat -c %Y -- "$here/central.json" 2>/dev/null || echo 0)")"
  state[running]="$now" state[running_commit]="$commit" state[running_made]="$made"
}

# Says that an update begins, to what is offered. $1 is the number of the order that asked for it, if one did.
# An update that cannot be written down does not begin: nobody could put right what became of it. The offer is
# there since the look, unless that could not be written.
update_begins() {
  local by=()
  [ "${state[offer]-}" = "$commit" ] || return 1
  [ -z "${1-}" ] || by=(order="$1" answer=taken)
  note_state phase=fetching run_at="$(stamp)" run_order="${1-}" ${by[@]+"${by[@]}"}
}

# How an update ended: `updated`, `failed` and why, or `wentBack`. The third time that one ends badly, the
# offer needs the computer.
update_ended() {
  local needs="${state[needs_computer]-}" failures="${state[failures]:-0}" offer=()
  local last=(last_offer="${state[offer]-}" last_result="$1" last_problem="${2-}" last_at="$(stamp)"
    last_run_at="${state[run_at]-}" last_run_order="${state[run_order]-}")
  if [ "$1" = updated ]; then
    offer=("${NO_OFFER[@]}")
  else
    failures=$((failures + 1))
    [ -n "$needs" ] || [ "$failures" -lt 3 ] || needs=failedThreeTimes
    case "${2-}" in historyChanged) needs=historyChanged ;; needsComputer) needs=needsAnswer ;; esac
    offer=(failures="$failures" needs_computer="$needs")
  fi
  note_state phase=idle "${NO_RUN[@]}" "${NO_LEFT[@]}" "${offer[@]}" "${last[@]}" || true
}

# That it was left before the change: on the computer, or, with `app`, by the order that is there. That is no
# failure, and how the update before it ended stays.
update_left() {
  local by=(left_order=)
  if [ "${1-}" = app ] && read_order && [ "$word" = leave ]; then by=(left_order="$number" order="$number" answer=taken); fi
  note_state phase=idle left_at="$(stamp)" left_run_at="${state[run_at]-}" left_run_order="${state[run_order]-}" \
    "${NO_RUN[@]}" "${by[@]}" || true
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
  more=$((${#new[@]} > 5 ? ${#new[@]} - 5 : 0))
  note_state phase=idle looked="$(stamp)" look_failed= offer="$1" \
    offer_made="$(stamp "$(in_source show -s --format=%ct "$1")")" \
    change1="${new[0]-}" change2="${new[1]-}" change3="${new[2]-}" change4="${new[3]-}" change5="${new[4]-}" \
    more_changes="$((more > 999 ? 999 : more))" needs_computer="$needs" failures="$failures" || true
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
  # A zero byte would be dropped here without a word.
  [ "$(in_source cat-file blob "$1:$CHANGES" 2>/dev/null | LC_ALL=C tr -cd '\0' | wc -c)" = 0 ] || return 0
  text="$(in_source cat-file blob "$1:$CHANGES" 2>/dev/null | iconv -f UTF-8 -t UTF-8 2>/dev/null)" || return 0
  is_visible "$text" || return 0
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

# Whether text $1 has only characters that can be seen, and spaces, tabs and line ends. The rest are those of
# control, of format (which can turn the direction of a text), of nobody yet, and some that show as nothing.
is_visible() {
  local code=0
  grep -qP '(?![\t\r])[\p{C}\p{Zl}\p{Zp}\x{34F}\x{115F}\x{1160}\x{17B4}\x{17B5}\x{180B}-\x{180F}\x{2800}\x{3164}\x{FE00}-\x{FE0F}\x{FFA0}\x{E0100}-\x{E01EF}]' <<<"$1" 2>/dev/null || code=$?
  [ "$code" = 1 ]
}

# Whether $sentence, as the file has it, is one that may be shown. It is as it reads afterwards.
is_sentence() {
  local pairs="${sentence//\\\\/}" hold=$'\x01' one
  [[ "$sentence" != *[[:cntrl:]]* ]] || return 1
  # No escape but the two.
  [[ "${pairs//\\\"/}" != *\\* ]] || return 1
  sentence="${sentence//\\\\/$hold}"
  sentence="${sentence//\\\"/\"}"
  sentence="${sentence//$hold/\\}"
  [ "${#sentence}" -ge 1 ] && [ "${#sentence}" -le 200 ] || return 1
  [[ "$sentence" != [[:space:]]* && "$sentence" != *[[:space:]] ]] || return 1
  # An address, a file's name, or a path, as far as this can tell.
  [[ "$sentence" != *://* && "$sentence" != *@* && "${sentence,,}" != *www.* ]] || return 1
  ! [[ "$sentence" =~ \.[[:alpha:]] || "$sentence" =~ (^|[^[:alnum:]])/ ]] || return 1
  # Only a date has two slashes in one word.
  for one in ${sentence//[*?[]/ }; do
    [[ "$one" != */*/* || "$one" =~ ^[0-9]+/[0-9]+/[0-9]+[^[:alnum:]/]*$ ]] || return 1
  done
}

# --- What a killed update left -----------------------------------------------------------------------

# For whoever has the lock: an update that the state speaks of is one that nobody works on. If the change
# began, everything runs again before this says how it ended.
settle() {
  read_state
  # What runs is no trial any more. It goes first: whoever reads `idle` finds nothing left to do.
  rm -f -- "$updates/trial"
  case "${state[phase]}" in
    idle) ;;
    fetching | building)
      # Whoever asked to leave it did not ask in vain, however it ended.
      if [ -n "$leaving" ] && [ "$leaving" = "${state[run_at]-}" ]; then update_left app; else update_ended failed interrupted; fi
      ;;
    changing)
      now_uses
      if [ -z "${state[run_at]-}" ]; then
        note_state phase=idle || true
      elif [ "$(fact commit)" = "${state[offer]-}" ]; then
        update_ended updated
      else
        update_ended wentBack
      fi
      ;;
    # A look that was cut off found nothing out. And of what is lost nothing is known.
    *) note_state phase=idle || true ;;
  esac
}

# The same, and brings up what `current` names if the change was cut off, or, with $1, if anything does not run.
# It fails if nothing starts.
mend() {
  read_state
  now_uses
  if [ -n "${1-}" ] || [ "${state[phase]}" = changing ] || on_trial; then
    # A page's service that cannot go on ends right after it listened.
    if all_run && { ! on_trial || { sleep 1; all_run; }; }; then
      it_ran
      # That of the version that runs may never have started.
      has_updater || start_updater
    else
      say "Not everything runs. Starting version $version..."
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

# How long the version that runs has to run before those from before the last go, in seconds.
KEEP="${FOLDBOTS_TEST_KEEP:-600}"
# How long a part has to be gone before the updater starts everything again, and how long from one time to the
# next. A version that ends again and again is not started without end.
GONE=20
AGAIN=300

# For how long a `start` may wait to be done, in seconds.
OLD=600

# The process that does something for the updater, what that is, and for which order. And the order that waits:
# its number, its word, the commit it names, and when it was written.
worker='' doing='' did='' number='' word='' wanted='' written=''

# The update that an order asked to leave, by when it began.
leaving=''
# An order that got no answer, and until when it is not tried again.
tried='' later=0

hand_to() {
  doing="$1" did="$number"
  "$1" &
  worker=$!
}

updater() {
  local me nap wait=30 rests=0 since='' swept='' touched=0 running tick
  need_set_up
  running="$version"
  exec {nap}<> <(:)
  # With no state there is something to put right first.
  note_state || true
  say "The updater waits for orders."
  while :; do
    # A second, with no process for it.
    read -r -t 1 -u "$nap" || true
    # Another one took its place, or `clean` deleted the folder.
    [ -f "$marker" ] || exit 0
    me=
    { read -r me <"$folder/pids/updater"; } 2>/dev/null || true
    [ -z "$me" ] || [ "$me" = "$$" ] || exit 0
    tick=
    if [ $((SECONDS - touched)) -ge 10 ]; then
      touched="$SECONDS" tick=yes
      [ ! -f "$updates/state" ] || touch -c -- "$updates/state" || true
    fi
    if [ -n "$worker" ] && ! kill -0 "$worker" 2>/dev/null; then
      if wait "$worker"; then
        [ "$doing" != sweep ] || swept=yes
      elif [ "$doing" = put_right ]; then
        # What does not start now, or cannot be written down, is tried again: nobody may be there to do it. But
        # not each second.
        rests=$((SECONDS + wait)) wait=$((wait < 300 ? wait * 2 : 600))
      fi
      # An order that this did not get to is tried again, and not each second.
      if [ "$doing" = obey ]; then tried="$did" later=$((SECONDS + 10)); fi
      worker=
    fi
    read_state
    if [ "${state[phase]}" = idle ]; then
      # A `back` can lead to a version that has no updater to take this one's place.
      [ -z "$tick" ] || [ -n "$worker" ] || [ "$(current 2>/dev/null)" = "$running" ] || exit 0
      [ "$wait" = 30 ] || { [ -n "$tick" ] && all_run && rests=0 wait=30; } || true
      if [ -n "$tick" ] && [ -z "$worker" ]; then
        if all_run || locked; then since=; else since="${since:-$SECONDS}"; fi
        if [ -n "$since" ] && [ $((SECONDS - since)) -ge "$GONE" ] && may_try && ! raised_lately; then
          since=
          hand_to put_right
        fi
      fi
    elif [ -z "$worker" ] && may_try && { ! locked || ! somebody_works; }; then
      hand_to put_right
    fi
    if [ "${state[phase]}" != lost ] && read_order; then answer_order; fi
    if [ -z "$worker$swept" ] && [ "$SECONDS" -ge "$KEEP" ] && [ "${state[phase]}" = idle ] && ! locked; then hand_to sweep; fi
  done
}

# Whether it may start things by itself now. Once T3 Code ran a program of the owner's, outside the bot's walls,
# each start would run it again. So the next one is the owner's.
may_try() { [ "$SECONDS" -ge "$rests" ] && [ ! -e "$updates/outside" ]; }

# Whether everything was started again a short while ago. The updater that did it is another one than this.
raised_lately() {
  local at
  at="$(stat -c %Y -- "$updates/raised" 2>/dev/null)" && [ $((EPOCHSECONDS - at)) -ge 0 ] && [ $((EPOCHSECONDS - at)) -lt "$AGAIN" ]
}

# The order in `asked`, if it is one: a plain file of this user that nobody else can open, of the one shape.
# Anything else is as if it were not there. The file is opened once, in a way that waits for nobody, and what
# was opened is what is looked at.
ASKED=$'^format=1\nnumber=([1-9][0-9]{0,17})\nword=(look\n|(start|leave)\noffer=([0-9a-f]{40,64})\n)$'
# With $1, only one whose number had no answer yet.
parse_order() {
  local file="$updates/asked" text='' about='' in
  [ -f "$file" ] && [ ! -L "$file" ] || return 1
  { exec {in}<>"$file"; } 2>/dev/null || return 1
  IFS= read -r -t 1 -N 257 -u "$in" text 2>/dev/null || true
  if [[ "$text" =~ $ASKED ]]; then
    number="${BASH_REMATCH[1]}" word="${BASH_REMATCH[3]:-look}" wanted="${BASH_REMATCH[4]}"
    [ -z "${1-}" ] || [ "$number" -gt "${state[order]}" ] || text=
    [ -z "$text" ] || about="$(stat -L -c '%f %u %h %s %Y' -- "/proc/$BASHPID/fd/$in" 2>/dev/null)" || about=
  fi
  exec {in}<&-
  # 8180 is a plain file with mode 0600. A character that `read` drops still counts in the size.
  written="${about##* }"
  [ -n "$text" ] && [ "${about% *}" = "8180 $UID 1 ${#text}" ]
}

# The same, when its number had no answer yet. One that is far away would use up all the others. Before the first
# answer nobody knows where the service is, so then it can be any that leaves enough.
FAR=1000000
read_order() {
  parse_order new && { [ "$number" -le $((state[order] + FAR)) ] || { [ "${state[order]}" = 0 ] && [ "${#number}" -lt 18 ]; }; }
}

# If that cannot be written, the order is here again a while later.
reply() { note_state order="$number" answer="$1" || { tried="$number" later=$((SECONDS + 10)); }; }

# Answers the order in hand, or gives it to a process of its own. One that has no answer yet is here again a
# second later.
answer_order() {
  local what='' who=''
  [ "$number" != "$tried" ] || [ "$SECONDS" -ge "$later" ] || return 0
  case "$word/${state[phase]}" in
    leave/changing)
      if [ -z "${state[run_at]-}" ]; then reply taken; elif [ "$wanted" = "${state[offer]-}" ]; then reply tooLate; else reply offerGone; fi
      ;;
    leave/fetching | leave/building)
      if [ "$wanted" != "${state[offer]-}" ]; then
        reply offerGone
      else
        # Whoever brings it hears this, also one that was typed, and writes the answer. If the change begins
        # first, it goes on, and the phase says so at the next look.
        leaving="${state[run_at]-}"
        read -r what who _ <"$folder/lock" || true
        if [ "$what" = update ] && holds_lock "$who"; then kill -USR1 "$who" 2>/dev/null || true; fi
      fi
      ;;
    */changing) if [ -n "${state[run_at]-}" ]; then reply updateOpen; else reply busy; fi ;;
    */fetching | */building) reply updateOpen ;;
    look/looking) reply taken ;;
    start/looking) reply busy ;;
    leave/looking) reply taken ;;
    *)
      # What was asked for a moment ago can still begin.
      [ -z "$worker" ] || return 0
      if [ "$word" = leave ]; then reply taken; else hand_to obey; fi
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
  # While this waits for the lock, the order can get its answer, or a later one can.
  has_answer() { [ "$number" -le "${state[order]}" ]; }
  busy() {
    read_state
    ! has_answer || exit 0
    if [ -n "${state[run_at]-}" ]; then reply updateOpen; else reply busy; fi
    exit 0
  }
  local since="$SECONDS"
  if [ "$word" = look ]; then as_command look; else as_command update; fi
  trap 'called_off app' USR1
  trap 'called_off interrupted' TERM
  ! has_answer || exit 0
  # What a killed command left can have the lock for minutes, and meanwhile another order can stand in the place of
  # this one. It is read again.
  [ $((SECONDS - since)) -lt 50 ] || exit 0
  # Something was killed while this waited. The updater puts that right first, and then does the order.
  [ "${state[phase]}" = idle ] || exit 0
  if [ "$word" = look ]; then
    if [ -n "${state[looked]-}" ] && [ "$(stamp $((EPOCHSECONDS - 60)))" \< "${state[looked]}" ] && ! [ "${state[looked]}" \> "$(stamp)" ]; then
      reply tooSoon
      exit 0
    fi
    look order="$number" answer=taken
    exit 0
  fi
  commit="${state[offer]-}"
  # Whoever asked for it long ago does not expect it now. A time that is still to come says nothing either.
  if [ $((EPOCHSECONDS - written)) -gt "$OLD" ] || [ $((written - EPOCHSECONDS)) -gt "$OLD" ]; then
    reply busy
  elif [ "$wanted" != "$commit" ]; then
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
  update_begins "$number" || fail "The update could not be written down. Is the disk full? Nothing was done."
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

# After an update that was killed, however far it was, and when a part of what should run is gone.
put_right() {
  busy() { exit 0; }
  trap let_go TERM
  as_command start
  if [ "${state[phase]}" = idle ]; then
    ! all_run || return 0
    say "A part of the test is gone, and nobody stopped it."
    touch -- "$updates/raised"
    note_state phase=changing || true
  fi
  mend all || fail "Nothing starts. Why is in $folder/logs/update.log"
  [ "${state[phase]}" = idle ] || fail "It could not be written down. Is the disk full?"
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
  [ ! -e "$updates/outside" ] || say "When T3 Code last started, it found a Claude Code or a Codex outside the bot's walls and ran it, or did not say clearly that it found none. Nothing starts it again but you. Before you do, read why in $folder/logs/found.log"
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

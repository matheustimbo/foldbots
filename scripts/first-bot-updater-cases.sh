# shellcheck shell=bash
# shellcheck disable=SC2154,SC2034,SC2329,SC2059,SC2016 # What scripts/first-bot-check.sh sets, and calls by name.
# The cases of the updater, for scripts/first-bot-check.sh: updates that a file asks for, as the page
# docs/update-files.md says. Here the file is written by the case, in the place of the central service.

# --- The two files ----------------------------------------------------------------------------------

# Writes order $1, the word $2 about commit $3, as the service does: whole, and then by its name.
writes() {
  { printf 'format=1\nnumber=%s\nword=%s\n' "$1" "$2"; [ -z "${3-}" ] || echo "offer=$3"; } >"$test/update/asked.new"
  chmod 600 "$test/update/asked.new"
}
asks() {
  writes "$@"
  mv -fT "$test/update/asked.new" "$test/update/asked"
}
told_of() { sed -n "s/^$1=//p" "$test/update/state"; }
tells() { [ "$(told_of "$1")" = "$2" ]; }
must_tell() { tells "$1" "$2" || die "the state says $1=$(told_of "$1"), and not $2: $(tr '\n' ' ' <"$test/update/state")"; }
answers() {
  until_true tells order "$1"
  must_tell answer "$2"
}
rests() { until_true tells phase idle; }

# Asks for a look as order $1, as if a minute had passed since the last.
looks() {
  sed 's/^looked=.*/looked=2026-01-01T00:00:00Z/' "$test/update/state" >"$test/update/state.case"
  chmod 600 "$test/update/state.case"
  mv -fT "$test/update/state.case" "$test/update/state"
  asks "$1" look
  answers "$1" taken
  rests
}
newest() { own_git -C "$at/tree" rev-parse HEAD; }
# What the next version says that it changes.
changes() { printf '%s' "$1" >"$at/tree/apps/web/changes.pt-BR.json"; }

# The next build waits, and says that it began.
holds_the_build() {
  touch "$at/orders/build-waits"
  rm -f "$at/orders/build-began"
}

updater_runs() { local one; one="$(pid updater 2>/dev/null)" && [ -n "$one" ] && runs "$one"; }
of_update() { naming "FOLDBOTS_UPDATE=$test"; }
nothing_left() { [ -z "$(pieces; of_update; naming "FOLDBOTS_UPDATER=$test"; naming "FOLDBOTS_FETCH=$test")" ]; }
worker() { cut -d' ' -f2 "$test/lock"; }

# Keeps every state that is there while the case goes on.
watches() {
  : >"$at/orders/states"
  # With no program for each look, since many cases do this at once.
  (
    exec {nap}<> <(:)
    while [ -d "$test" ] && [ ! -e "$at/orders/seen-enough" ]; do
      now="$(<"$test/update/state")" && printf '%s\n' "$now"
      read -r -t 0.05 -u "$nap" || true
    done
  ) >>"$at/orders/states" 2>/dev/null &
}
# Whether each line that was ever in the state is one the page has, and the phases came in the order $1. One
# that was very short may have been missed.
watched() {
  local time='[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z' phase left="$1 " strange
  touch "$at/orders/seen-enough"
  strange="$(grep -vE -e "^(since|running_made|run_at|looked|offer_made|last_at|last_run_at|left_at|left_run_at)=$time\$" -e '^(order|running|run_order|more_changes|failures|last_run_order|left_run_order|left_order)=[0-9]+$' \
    -e '^(running_commit|offer|last_offer)=[0-9a-f]{40}$' -e '^phase=(idle|looking|fetching|building|changing)$' -e '^(format=1|look_failed=yes)$' \
    -e '^answer=(taken|offerGone|needsComputer|updateOpen|tooLate|tooSoon|busy)$' -e '^needs_computer=(failedThreeTimes|needsAnswer|historyChanged)$' \
    -e '^last_result=(updated|failed|wentBack)$' -e '^last_problem=(noRoom|networkLost|cannotBuild|interrupted|historyChanged|needsComputer)$' \
    -e '^change[1-5]=([^/]|[[:alnum:]]/)+$' "$at/orders/states" | sort -u)" || true
  [ -z "$strange" ] || die "the state held: $strange"
  for phase in $(sed -n 's/^phase=//p' "$at/orders/states" | uniq); do
    case "$left" in *"$phase "*) left="${left#*"$phase "}" ;; *) die "the phases were: $(sed -n 's/^phase=//p' "$at/orders/states" | uniq | tr '\n' ' ')" ;; esac
  done
}

# Whether every state that was ever there is one that the service reads: `run_at` is there from `fetching` to the
# write that says how the update ended, with its offer, and of each group all is there or nothing. $1 is what the
# case is about. `changing` with no `run_at` is there only when the case says so with $2.
told_whole() {
  local wrong
  touch "$at/orders/seen-enough"
  wrong="$(alone="${2-}" awk '
    function has(key) { return key in said }
    function look(  key, last, left) {
      if (!has("phase")) return
      last = left = 0
      for (key in said) { if (key ~ /^last_/) last++; if (key ~ /^left_/) left++ }
      if (has("run_at") && (said["phase"] ~ /^(idle|looking)$/ || !has("offer"))) print "a run that is none: " all
      if (!has("run_at") && (has("run_order") || said["phase"] ~ /^(fetching|building)$/ || (said["phase"] == "changing" && ENVIRON["alone"] == ""))) print "no run_at: " all
      if (last && !(has("last_offer") && has("last_result") && has("last_at") && has("last_run_at") && (has("last_problem") == (said["last_result"] == "failed")))) print "a part of last_: " all
      if (left && !(has("left_at") && has("left_run_at"))) print "a part of left_: " all
    }
    /^format=1$/ { look(); delete said; all = "" }
    { said[substr($0, 1, index($0, "=") - 1)] = substr($0, index($0, "=") + 1); all = all " " $0 }
    END { look() }' "$at/orders/states" | sort -u | sed -n 1,3p)"
  [ -z "$wrong" ] || die "$1: the service reads no such state: $wrong"
}

# --- The cases --------------------------------------------------------------------------------------

updater_brings_what_a_file_asks_for() {
  talked
  watches
  updater_runs || die "start brought up no updater"
  must_tell running 1
  must_tell order 0
  [ "$(stat -c %a "$test/update/state")" = 600 ] || die "others can read the state"
  changes $'[\n  "O \\"botão\\" novo.",\n  "Duas e/ou três."\n]\n'
  publish 2
  looks 1
  must_tell offer "$(newest)"
  must_tell change1 'O "botão" novo.'
  must_tell change2 'Duas e/ou três.'
  must_tell more_changes 0
  must_tell running_commit "$(own_git -C "$at/tree" rev-parse HEAD~)"
  [ "$(number)" = 1 ] || die "a look changed the version"
  asks 2 look
  answers 2 tooSoon
  local before bot
  before="$(whole "$test/v/1")"
  (exec setsid env -i HOME="$test/bots/lia/state" "$node" "$root/scripts/first-bot-stand-in.mjs" session "$at/orders") &
  bot=$!
  until_true grep -qx session "$at/orders/session"
  asks 3 start "$(newest)"
  answers 3 taken
  rests
  must_tell last_result updated
  must_tell last_offer "$(newest)"
  must_tell last_run_order 3
  [ -n "$(told_of last_run_at)" ] || die "the state does not say when the update began"
  must_tell run_at ""
  must_tell run_order ""
  must_tell running 2
  must_tell running_commit "$(newest)"
  must_tell offer ""
  must_tell answer taken
  page_says "{\"version\":\"2\",$all_of_it"
  all_run
  ! runs "$bot" || die "the bot of the old version still works"
  [ "$before" = "$(whole "$test/v/1")" ] || die "the old version changed"
  updater_runs || die "no updater runs after the update"
  grep -q "by the script of 2" "$test/logs/updater.log" || die "it is not the new version's"
  # The service writes the same order again, as it does when it starts.
  local state
  state="$(cat "$test/update/state")"
  rm "$at/orders/build-began"
  asks 3 start "$(newest)"
  sleep 4
  [ "$state" = "$(cat "$test/update/state")" ] && [ ! -e "$at/orders/build-began" ] || die "an order that was done is done again"
  watched "idle looking idle fetching building changing idle"
  # Whoever looks at the file's time knows that the updater is there.
  touch -d '1 hour ago' "$test/update/state"
  touched() { [ $(($(date +%s) - $(stat -c %Y "$test/update/state"))) -lt 600 ]; }
  until_true touched
  run status
  says "the updater: running"
  run stop
  is 0
  nothing_left || die "something still runs"
  # Nobody touched the checkout, so it is older than what runs now.
  run setup
  is 1
  says "Nothing was changed"
  [ "$(number)" = 2 ] || die "an older checkout was set up over it"
}

updater_ignores_what_is_no_order() {
  talked
  publish 2
  looks 5
  local state offer
  offer="$(newest)"
  # Were one of these taken, it would look again, or bring the version.
  sed -i 's/^looked=.*/looked=2026-01-01T00:00:00Z/' "$test/update/state"
  state="$(cat "$test/update/state")"
  rm -f "$at/orders/build-began"
  ignored() {
    sleep 2.5
    [ "$state" = "$(cat "$test/update/state")" ] || die "$1: the state changed: $(diff <(echo "$state") "$test/update/state")"
    updater_runs || die "$1: the updater ended"
    [ ! -e "$at/orders/build-began" ] || die "$1: it builds"
    rm -rf "$test/update/asked"
  }
  words() {
    printf "$2" >"$test/update/asked.new"
    chmod 600 "$test/update/asked.new"
    mv "$test/update/asked.new" "$test/update/asked"
    ignored "$1"
  }
  asks 5 start "$offer"
  ignored "a number that was done"
  asks 4 start "$offer"
  ignored "an older number"
  asks 50 change "$offer"
  ignored "an unknown word"
  words "a command for a number" "format=1\nnumber=50\$(touch $at/ran)\nword=look\n"
  words "a command for an offer" "format=1\nnumber=50\nword=start\noffer=\$(touch $at/ran)\n"
  words "a number with a sum in it" 'format=1\nnumber=order[$(touch x)]\nword=look\n'
  words "a zero in front" 'format=1\nnumber=050\nword=look\n'
  words "a number that is too big" 'format=1\nnumber=99999999999999999999\nword=look\n'
  words "a number that is far away" 'format=1\nnumber=1000006\nword=look\n'
  words "another format" 'format=2\nnumber=50\nword=look\n'
  words "a line too many" 'format=1\nnumber=50\nword=look\nbranch=other\n'
  words "a start with no offer" 'format=1\nnumber=50\nword=start\n'
  words "a file that is cut" 'format=1\nnumber=50\nword=look'
  words "a file that is too long" "format=1\nnumber=50\nword=look\n$(printf '%0300d' 0)\n"
  words "a zero byte" 'format=1\nnumber=50\nword=look\n\0'
  # Each of these is a good order but for one thing, from the moment it has the name.
  writes 50 look
  chmod 644 "$test/update/asked.new"
  mv "$test/update/asked.new" "$test/update/asked"
  ignored "a file that others can read"
  writes 50 look
  mv "$test/update/asked.new" "$at/elsewhere"
  ln -s "$at/elsewhere" "$test/update/asked"
  ignored "a link"
  ln "$at/elsewhere" "$test/update/asked"
  ignored "a file with a second name"
  mkdir "$test/update/asked"
  ignored "a folder"
  mkfifo -m 600 "$test/update/asked"
  ignored "a pipe"
  [ ! -e "$at/ran" ] || die "it ran a word of the file"
  # An order of another commit has an answer, and that is all it does.
  asks 50 start "$(own_git -C "$at/tree" rev-parse HEAD~)"
  answers 50 offerGone
  [ "$(grep -vE '^(order|answer)=' <<<"$state")" = "$(grep -vE '^(order|answer)=' "$test/update/state")" ] || die "another commit changed the state"
  [ ! -e "$at/orders/build-began" ] || die "it builds another commit"
  # None of them used the number up, nor kept the updater from the next.
  asks 51 look
  answers 51 taken
  rests
  run stop
  is 0
}

updater_leaves_an_update_until_the_change() {
  talked
  publish 2
  looks 1
  local offer before running
  offer="$(newest)" before="$(whole "$test/v/1")" running="$(pids)"
  holds_the_build
  asks 2 start "$offer"
  until_true tells phase building
  until_true test -e "$at/orders/build-began"
  must_tell run_order 2
  asks 3 leave "$(own_git -C "$at/tree" rev-parse HEAD~)"
  answers 3 offerGone
  must_tell phase building
  asks 4 leave "$offer"
  answers 4 taken
  must_tell phase idle
  must_tell offer "$offer"
  must_tell last_result ""
  must_tell failures ""
  must_tell run_at ""
  must_tell left_run_order 2
  must_tell left_order 4
  [ -n "$(told_of left_at)" ] && [ -n "$(told_of left_run_at)" ] || die "the state does not say when it was left"
  [ -z "$(of_update)" ] || die "the build still runs"
  [ "$running" = "$(pids)" ] && [ "$before" = "$(whole "$test/v/1")" ] || die "something changed"
  [ "$(cd "$test/v" && echo *)" = 1 ] || die "a part of the new version is there"
  # Once more, with nothing to leave.
  asks 5 leave "$offer"
  answers 5 taken
  rm "$at/orders/build-waits"
  touch "$at/orders/node-waits-2"
  rm -f "$at/orders/node-began"
  asks 6 start "$offer"
  until_true test -e "$at/orders/node-began"
  asks 7 leave "$offer"
  answers 7 tooLate
  must_tell phase changing
  rm "$at/orders/node-waits-2"
  rests
  must_tell last_result updated
  must_tell left_at ""
  must_tell left_order ""
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}

# An update asked for in the file is cut off at step $1, three times: only what brings it is killed, then the
# updater too, and then the owner types `stop`. $2 is what the state says of the first two.
cut_at() {
  local step="$1" result="$2" version=1 next one
  hold="$step"
  talked
  watches
  # Brings version $1 up to the step, by the orders $2 and $3.
  up_to_it() {
    rm -f "$test/update/held"
    publish "$1"
    looks "$2"
    asks "$3" start "$(newest)"
    until_true test -e "$test/update/held"
  }
  # $1 is how it ended, and $2 the version that a whole update would have given.
  must_be() {
    [ "$1" != updated ] || version="$2"
    must_tell last_result "$1"
    must_tell last_problem "$([ "$1" != failed ] || echo interrupted)"
    must_tell running "$(number)"
    must_tell running_commit "$(sed -n 's/^commit=//p' "$test/v/$(number)/version")"
    page_says "{\"version\":\"$version\",$all_of_it"
    all_run
    updater_runs || die "$step: no updater runs"
    grep -qzxF -e "$test/v/$(number)/first-bot.sh" "/proc/$(pid updater)/cmdline" || die "$step: the updater is of another version"
    # A version that ran is on trial no more: the next \`start\` would go back from it, without what was said.
    [ ! -e "$test/update/trial" ] || die "$step: version $(cat "$test/update/trial") is still on trial"
  }
  up_to_it 2 1 2
  # shellcheck disable=SC2046 # PIDs, one per word.
  kill -KILL "$(worker)" $(of_update) 2>/dev/null || true
  rests
  must_be "$result" 2

  up_to_it 3 3 4
  # shellcheck disable=SC2046 # PIDs, one per word.
  kill -KILL "$(pid updater)" "$(worker)" $(of_update) 2>/dev/null || true
  run start
  case "$step" in
    stopped | copied | started | renamed)
      is 0
      [[ "$(tail -n 1 <<<"$said")" = "ready: http://127.0.0.1:$page/pair#"* ]] || die "$step: no link"
      ;;
    *)
      is 1
      says "running already"
      says "The updater had ended"
      ;;
  esac
  must_tell phase idle
  must_be "$result" 3

  up_to_it 4 5 6
  # Whoever looks at the time of the file knows in every phase that the updater is there.
  touch -d '1 hour ago' "$test/update/state"
  touched() { [ $(($(date +%s) - $(stat -c %Y "$test/update/state"))) -lt 600 ]; }
  until_true touched
  (as_owner "$script" stop) </dev/null >"$at/stopped" 2>&1 &
  one=$!
  until_true grep -q "Waiting for \`update\` to end" "$at/stopped"
  if [ "$result" != failed ]; then
    # From here on it goes to its end first.
    sleep 1
    runs "$one" || die "$step: stop did not wait"
    rm "$test/update/held"
    result=updated
  fi
  wait "$one" || die "$step: stop failed: $(cat "$at/stopped")"
  nothing_left || die "$step: something still runs"
  [ "$result" != failed ] || [ "$(cd "$test/v" && echo *)" = 1 ] || die "$step: a part of the new version is there"
  must_tell phase idle
  hold=
  run start
  is 0
  must_be "$result" 4
  told_whole "$step"
  run stop
  is 0
}
updater_cut_off_once_it_fetched() { cut_at fetched failed; }
updater_cut_off_once_it_checked() { cut_at checked failed; }
updater_cut_off_once_it_built() { cut_at built failed; }
updater_cut_off_once_the_version_is_made() { cut_at made failed; }
updater_cut_off_once_everything_stopped() { cut_at stopped wentBack; }
updater_cut_off_once_the_data_are_copied() { cut_at copied wentBack; }
updater_cut_off_once_the_engine_and_the_node_started() { cut_at started wentBack; }
updater_cut_off_once_the_version_changed_its_name() { cut_at renamed updated; }
updater_cut_off_once_the_page_listens() { cut_at listening updated; }
updater_cut_off_at_its_end() { cut_at changed updated; }

# Only the updater is killed. What it began goes on, and leaves another one.
updater_is_not_needed_by_what_it_began() {
  talked
  publish 2
  looks 1
  holds_the_build
  asks 2 start "$(newest)"
  until_true test -e "$at/orders/build-began"
  kill -KILL "$(pid updater)"
  rm "$at/orders/build-waits"
  rests
  must_tell last_result updated
  page_says "{\"version\":\"2\",$all_of_it"
  updater_runs || die "no updater runs"
  run stop
  is 0
  nothing_left || die "something still runs"
}

# A look that gets no answer and does not end: a command that is typed goes first, and so does `stop`.
updater_looks_and_holds_nobody_up() {
  talked
  # It has a minute, and would wait for the look for ever.
  in_a_minute() {
    local one
    (as_owner "$script" "$1") </dev/null >"$at/said" 2>&1 &
    one=$!
    over() { ! runs "$one"; }
    patience=60
    until_true over
    patience=300
    wait "$one" || die "$1 failed: $(cat "$at/said")"
  }
  mv "$at/published" "$at/away"
  cp -R "$at/away" "$at/published"
  rm "$at/published/HEAD"
  mkfifo "$at/published/HEAD"
  asks 1 look
  until_true tells phase looking
  in_a_minute restart-server
  rests
  # Nobody knows how a look that was cut off would have ended.
  must_tell look_failed ""
  must_tell looked ""
  must_tell last_result ""
  sed -i 's/^looked=.*/looked=2026-01-01T00:00:00Z/' "$test/update/state"
  asks 2 look
  until_true tells phase looking
  in_a_minute stop
  must_tell phase idle
  nothing_left || die "something still runs"
  # A look that ended at a time that is still to come is not one of a moment ago: a clock was wrong.
  rm -r "$at/published"
  mv "$at/away" "$at/published"
  run start
  is 0
  echo looked=2099-01-01T00:00:00Z >>"$test/update/state"
  asks 3 look
  answers 3 taken
  rests
  [[ "$(told_of looked)" != 2099* ]] || die "it did not look"
  run stop
  is 0
}

# On a slow computer the look needs a while to end. Whoever types a command waits for that.
updater_is_waited_for_when_a_look_ends_slowly() {
  talked
  local silent look one
  from_a_silent_server
  asks 1 look
  until_true test -e "$at/silent.asked"
  look="$(worker)"
  kill -STOP "$look"
  (as_owner "$script" restart-server) </dev/null >"$at/said" 2>&1 &
  one=$!
  sleep 9
  runs "$one" || die "it did not wait: $(cat "$at/said")"
  kill -CONT "$look"
  wait "$one" || die "restart-server failed: $(cat "$at/said")"
  rests
  must_tell look_failed ""
  run stop
  is 0
  kill "$silent"
}

# The new version does not start, and the owner is told that the old one runs.
updater_says_that_it_went_back() {
  talked
  watches
  publish 2
  looks 1
  touch "$at/orders/node-refuses-2"
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result wentBack
  must_tell last_problem ""
  must_tell failures 1
  must_tell running 1
  must_tell offer "$(newest)"
  page_says "{\"version\":\"1\",$all_of_it"
  updater_runs || die "no updater runs"
  watched "idle looking idle fetching building changing idle"
  run stop
  is 0
}

# One update at a time, wherever it was asked for, and each says of the other what is so.
updater_and_a_typed_update_take_turns() {
  talked
  publish 2
  looks 1
  local one
  holds_the_build
  asks 2 start "$(newest)"
  until_true test -e "$at/orders/build-began"
  asks 3 start "$(newest)"
  answers 3 updateOpen
  asks 4 look
  answers 4 updateOpen
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  one=$!
  has_ended() { ! runs "$one"; }
  until_true has_ended
  ! wait "$one" || die "two updates ran at once"
  grep -q "asked for in the app is at work" "$at/said" || die "it does not say who is at work: $(cat "$at/said")"
  run status
  says "An update that was asked for in the app is at work"
  rm "$at/orders/build-waits" "$at/orders/build-began"
  rests
  must_tell last_result updated
  [ "$(cd "$test/v" && echo *)" = "1 2" ] || die "these versions are there: $(ls "$test/v")"
  # The other way round.
  publish 3
  holds_the_build
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  one=$!
  until_true test -e "$at/orders/build-began"
  must_tell phase building
  must_tell offer "$(newest)"
  asks 5 start "$(newest)"
  answers 5 updateOpen
  asks 6 leave "$(newest)"
  answers 6 taken
  ! wait "$one" || die "an update that was left says that it is well"
  grep -q "ended before it changed anything" "$at/said" || die "it does not say what became of it: $(cat "$at/said")"
  must_tell last_result updated
  must_tell last_run_order 2
  must_tell left_run_order ""
  must_tell left_order 6
  rm "$at/orders/build-waits"
  # One that is typed and has not begun yet is a command like any other.
  hold=checked
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  one=$!
  until_true test -e "$test/update/held"
  asks 7 look
  answers 7 busy
  rm "$test/update/held"
  wait "$one" || die "the typed update failed: $(cat "$at/said")"
  hold=
  must_tell last_result updated
  must_tell last_run_order ""
  [ -n "$(told_of last_run_at)" ] || die "the state does not say when the typed update began"
  must_tell running 3
  page_says "{\"version\":\"3\",$all_of_it"
  run stop
  is 0
}

# The version that runs asks for the room by its own number, which can be less than what the new one needs: the first
# with a page made by Flutter needs more than any before it. An older script knows no reason of the new one's but in the state.
updater_says_that_the_new_version_needs_more_room() {
  talked
  sed -i -E 's/^(FIRST|NEXT)_BUILD=.*/\1_BUILD=1500/' "$test/v/1/first-bot-update.sh"
  touch "$test/update/built"
  run stop
  is 0
  run start
  is 0
  watches
  publish 2
  looks 1
  local running
  running="$(pids)"
  printf '#!/bin/bash\n[[ "$*" = *avail* ]] || exec /usr/bin/df "$@"\nprintf "Avail\\n3000\\n"\n' >"$at/path/df"
  chmod 755 "$at/path/df"
  rm "$at/orders/build-began"
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result failed
  must_tell last_problem noRoom
  must_tell failures 1
  [ ! -e "$at/orders/build-began" ] || die "it began to build"
  [ "$running" = "$(pids)" ] || die "something was started again"
  [ "$(cd "$test/v" && echo *)" = 1 ] || die "a part of the new version is there"
  # The state says that it ended before the log says why.
  until_true grep -q "not enough room on the disk" "$test/logs/update.log"
  rm "$at/path/df"
  asks 3 start "$(newest)"
  answers 3 taken
  rests
  must_tell last_result updated
  run stop
  is 0
}

updater_says_why_it_failed() {
  talked
  watches
  publish 2
  looks 1
  local running first offer
  running="$(pids)" first="$(own_git -C "$at/tree" rev-parse HEAD~)" offer="$(newest)"
  # The order $1 fails for the reason $2, as the update number $3 to this offer that does.
  fails() {
    asks "$1" start "$offer"
    answers "$1" taken
    rests
    must_tell last_result failed
    must_tell last_problem "$2"
    must_tell failures "$3"
    must_tell offer "$offer"
    [ "$running" = "$(pids)" ] || die "$2: something was started again"
    [ "$(cd "$test/v" && echo *)" = 1 ] || die "$2: a part of the new version is there"
  }
  mv "$at/published" "$at/away"
  fails 2 networkLost 1
  mv "$at/away" "$at/published"
  printf '#!/bin/bash\n[[ "$*" = *avail* ]] || exec /usr/bin/df "$@"\nprintf "Avail\\n10\\n"\n' >"$at/path/df"
  chmod 755 "$at/path/df"
  fails 3 noRoom 2
  rm "$at/path/df"
  must_tell needs_computer ""
  touch "$at/orders/build-fails"
  fails 4 cannotBuild 3
  grep -q /home/planted "$test/logs/update.log" || die "the case planted no path in the log"
  must_tell needs_computer failedThreeTimes
  rm "$at/orders/build-fails" "$at/orders/build-began"
  asks 5 start "$offer"
  answers 5 needsComputer
  must_tell phase idle
  [ ! -e "$at/orders/build-began" ] || die "it tries a fourth time"
  looks 6
  must_tell needs_computer failedThreeTimes
  run status
  says "It failed three times"
  # Another commit begins anew. This one asks what only `setup` asks.
  publish 3
  sed -i "3i [ \"\${1-}\" != version-make ] || exit 3" "$at/tree/scripts/first-bot.sh"
  own_git -C "$at/tree" commit -q -a --amend -m 'version 3'
  own_git -C "$at/tree" push -q -f "$at/published" HEAD:main
  offer="$(newest)"
  looks 7
  must_tell needs_computer ""
  must_tell failures ""
  fails 8 needsComputer 1
  must_tell needs_computer needsAnswer
  looks 9
  must_tell needs_computer needsAnswer
  # The offer is taken back, and the history is another one.
  publish 4
  offer="$(newest)"
  looks 10
  must_tell needs_computer ""
  own_git -C "$at/tree" reset -q --hard "$first"
  publish other
  fails 11 historyChanged 1
  must_tell needs_computer historyChanged
  # Nor is one offered that does not come after what runs.
  own_git -C "$at/tree" checkout -q --orphan alone
  publish alone
  looks 12
  must_tell offer "$(newest)"
  must_tell needs_computer historyChanged
  asks 13 start "$(newest)"
  answers 13 needsComputer
  # A look that gets no answer leaves the offer.
  mv "$at/published" "$at/away"
  looks 14
  must_tell look_failed yes
  must_tell offer "$(newest)"
  [ "$running" = "$(pids)" ] || die "something was started again"
  touch "$at/orders/seen-enough"
  ! grep -aE '/|made up|MADE-UP' "$at/orders/states" || die "the state held a path or a line of the log"
  run stop
  is 0
}

updater_has_nothing_of_the_owners_environment() {
  talked
  publish 2
  looks 1
  names() { tr '\0' '\n' <"/proc/$1/environ" | sed 's/=.*//' | sort | tr '\n' ' '; }
  [ "$(names "$(pid updater)")" = "FOLDBOTS_TEST FOLDBOTS_TEST_HOME FOLDBOTS_UPDATER HOME LANG PATH " ] || die "the updater has: $(names "$(pid updater)")"
  tr '\0' '\n' <"/proc/$(pid updater)/environ" | grep -qxF "HOME=$test/update/home" || die "it has the owner's home"
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  grep -q '^FOLDBOTS_UPDATE=' "$at/orders/build-environment" || die "the case saw no process of the build"
  grep -q '^FOLDBOTS_UPDATER=' "$at/orders/build-environment" || die "the case did not look as far as the updater"
  ! grep -qF -e MADE-UP-word -e OWNERS_OWN -e ANTHROPIC "$at/orders/build-environment" || die "the owner's environment is in the build"
  [ -z "$(find "$at/home" -mindepth 1 -newer "$at/orders/session" ! -path "$at/home/.claude*")" ] || die "something was written in the owner's home"
  run stop
  is 0
}

# The versions from before the last go after a while, and what `back` needs or left does not.
updater_deletes_old_versions_later() {
  keep=20
  talked
  publish 2
  run update --yes
  is 0
  publish 3
  run update --yes
  is 0
  are_there() { [ "$(cd "$test/v" && echo *)" = "$1" ]; }
  sleep 5
  are_there "1 2 3" || die "an old version went at once: $(ls "$test/v")"
  until_true are_there "2 3"
  # What was offered to the version that `back` leaves is not said of the other, and orders keep their count.
  publish 4
  looks 41
  run back --yes
  is 0
  must_tell running 2
  must_tell offer ""
  # The next look is not one too many: what the last one found went with the offer.
  must_tell looked ""
  must_tell last_result ""
  must_tell order 41
  updater_runs || die "no updater runs"
  sleep $((keep + 5))
  are_there "2 3" || die "after back these are there: $(ls "$test/v")"
  page_says '{"version":"2","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}

# The file that says what changed is of somebody else, and is only read.
updater_reads_what_changed() {
  first_changes='["Já está."]'
  talked
  local order=0 long
  long="$(printf 'ã%.0s' {1..200})"
  # The offer has the sentences $3 and on, and $2 more, when the file is $1.
  offers() {
    local more="$2" nth
    order=$((order + 1))
    changes "$1"
    shift 2
    publish "$((order + 1))"
    looks "$order"
    must_tell offer "$(newest)"
    for nth in 1 2 3 4 5; do must_tell "change$nth" "${!nth-}"; done
    must_tell more_changes "$more"
  }
  none() { offers "$1" 0; }
  offers '["Nova.", "Já está."]' 0 Nova.
  offers '["Um.","Dois.","Um.","Três.","Quatro.","Já está.","Cinco.","Seis.","Sete."]' 2 Um. Dois. Três. Quatro. Cinco.
  offers "[\"$long\", \"Uma \\\\ barra, \\\"aspas\\\" & \$(id) \`id\` * %s.\"]" 0 "$long" "Uma \\ barra, \"aspas\" & \$(id) \`id\` * %s."
  offers '["Pedro e/ou Ana, em 23/12/2026.", "A versão 2.0... ficou 1.5 vez mais rápida."]' 0 "Pedro e/ou Ana, em 23/12/2026." "A versão 2.0... ficou 1.5 vez mais rápida."
  none "[\"$long\", \"Uma \\\\ barra, \\\"aspas\\\" & um \$(touch $at/ran | cat).\"]"
  none "[\"Boa.\", \"${long}a\"]"
  none '["Boa.", "Em /home/planted/arquivo."]'
  none '["Boa.", "Em home/planted/arquivo."]'
  none '["Boa.", "Em main.rs."]'
  none '["Boa.", "Veja https://example.invalid."]'
  none '["Boa.", "Veja exemplo.com/entrar"]'
  none '["Boa.", "Veja exemplo.com"]'
  none '["Boa.", "Escreva a alguem@exemplo"]'
  none '["Boa.",]'
  none '["Boa." "Outra."]'
  none '["Boa.", 7]'
  none '{"a": "Boa."}'
  none '["Boa.", "Com \u0041."]'
  none $'["Boa.", "Duas\nlinhas."]'
  none $'["Boa.", "Um\ttab."]'
  none $'["Boa.", "Um \x1b[31mvermelho."]'
  none $'["Boa.", "\xff."]'
  # What turns the direction of a text, and what shows as nothing.
  none $'["Boa.", "Um \u202etxet."]'
  none $'["Boa.", "Um \u200bnada."]'
  none $'["Boa.", "Um \u3164nada."]'
  none '["Boa."] x'
  none '["Boa."'
  none ''
  none "[\"Boa.\"$(printf '%070000d' 0 | tr 0 ' ')]"
  # A zero byte, which bash drops.
  printf '["Boa.", "Um \0nada."]' >"$at/tree/apps/web/changes.pt-BR.json"
  publish zero
  looks 80
  must_tell offer "$(newest)"
  must_tell change1 ""
  rm "$at/tree/apps/web/changes.pt-BR.json"
  ln -s /etc/hostname "$at/tree/apps/web/changes.pt-BR.json"
  publish link
  looks 90
  must_tell change1 ""
  own_git -C "$at/tree" rm -q -f apps/web/changes.pt-BR.json
  mkdir -p "$at/tree/apps/web"
  publish none
  looks 91
  must_tell offer "$(newest)"
  must_tell change1 ""
  [ ! -e "$at/ran" ] || die "it ran a word of the file"
  run stop
  is 0
}

# --- What holds for a typed update holds here, where nobody is at the computer ------------------------

# Clones that a death in the middle left, below a repository of the owner's. A look and an update both keep
# out of that one.
updater_stays_out_of_the_repository_above() {
  local up before how number=0 next=1
  puts_a_repository_above
  talked
  own_git clone -q "$at/published" "$test/update/source"
  before="$(above)"
  for how in is_empty has_an_empty_head has_no_git; do
    next=$((next + 1))
    publish "$next"
    "$how" "$test/update/source"
    looks $((number += 1))
    [ "$before" = "$(above)" ] || die "$how: a look changed the repository above: $(diff <(echo "$before") <(above))"
    must_tell offer "$(newest)"
    "$how" "$test/update/source"
    asks $((number += 1)) start "$(newest)"
    answers "$number" taken
    rests
    [ "$before" = "$(above)" ] || die "$how: the repository above changed: $(diff <(echo "$before") <(above))"
    must_tell last_result updated
    page_says "{\"version\":\"$next\",$all_of_it"
  done
  run stop
  is 0
}

# git's settings could send the fetch anywhere, also those in the home that the updater itself has.
updater_uses_no_git_settings_but_its_own() {
  talked
  publish 2
  local where
  for where in "$at/home" "$test/engine-home" "$test/update/home"; do
    mkdir -p "$where/.config/git"
    printf '[url "/nowhere/"]\n\tinsteadOf = %s\n' "$at/published" | tee "$where/.gitconfig" >"$where/.config/git/config"
  done
  looks 1
  must_tell look_failed ""
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  run stop
  is 0
}

# What `back` left has the messages since the update. It outlives the updates that fail, before the change and
# in it, and goes a while after one that ends well.
updater_keeps_what_back_left() {
  keep=15
  talked
  publish 2
  run update --yes
  is 0
  echo "a later message" >>"$test/v/2/central/said"
  run back --yes
  is 0
  local left
  left="$(whole "$test/v/2")"
  is_kept() { [ "$left" = "$(whole "$test/v/2")" ] || die "$1: what back left is not as it was"; }
  # A look that is cut off, and one that gets no answer.
  mv "$at/published" "$at/away"
  cp -R "$at/away" "$at/published"
  rm "$at/published/HEAD"
  mkfifo "$at/published/HEAD"
  asks 1 look
  until_true tells phase looking
  run restart-server
  is 0
  rests
  is_kept "a look that is cut off"
  sed -i '/^looked=/d' "$test/update/state"
  asks 2 look
  until_true tells phase looking
  run stop
  is 0
  is_kept "a look that \`stop\` ends"
  run start
  is 0
  rm -r "$at/published"
  looks 3
  must_tell look_failed yes
  is_kept "a look that gets no answer"
  mv "$at/away" "$at/published"
  looks 4
  mv "$at/published" "$at/away"
  asks 5 start "$(newest)"
  answers 5 taken
  rests
  must_tell last_problem networkLost
  is_kept "a fetch that fails"
  mv "$at/away" "$at/published"
  holds_the_build
  asks 6 start "$(newest)"
  until_true test -e "$at/orders/build-began"
  asks 7 leave "$(newest)"
  answers 7 taken
  is_kept "an update that is left"
  rm "$at/orders/build-waits"
  touch "$at/orders/build-fails"
  asks 8 start "$(newest)"
  answers 8 taken
  rests
  must_tell last_problem cannotBuild
  is_kept "a build that fails"
  rm "$at/orders/build-fails"
  # The page's service says that it listens, and dies a moment later.
  touch "$at/orders/server-dies-2"
  asks 9 start "$(newest)"
  answers 9 taken
  rests
  must_tell last_result wentBack
  must_tell running 1
  all_run
  is_kept "a page that dies"
  # The updater that is there now had its time to delete what is old.
  sleep $((keep + 5))
  is_kept "a while later"
  # This offer failed three times. Another one ends well.
  publish 3
  looks 10
  asks 11 start "$(newest)"
  answers 11 taken
  rests
  must_tell last_result updated
  must_tell running 4
  is_kept "just after an update"
  they_went() { [ "$(cd "$test/v" && echo *)" = "1 4" ]; }
  until_true they_went
  page_says '{"version":"3","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}

# `current` is empty, or gone, while everything runs. The highest version is what `back` left.
updater_finds_the_version_when_current_is_lost() {
  talked
  publish 2
  run update --yes
  is 0
  run back --yes
  is 0
  publish 3
  local how one number=0
  one="$(pid updater)"
  for how in emptied gone; do
    if [ "$how" = gone ]; then rm "$test/current"; else : >"$test/current"; fi
    # It looks at `current` every ten seconds.
    sleep 12
    runs "$one" || die "$how: the updater ended"
    # This one it answers itself, and says which version runs.
    asks $((number += 1)) leave "$(newest)"
    answers "$number" taken
    must_tell running 1
    # It has no lock while it waits, so it only reads.
    if [ "$how" = gone ]; then [ ! -e "$test/current" ]; else [ ! -s "$test/current" ]; fi || die "$how: the updater wrote \`current\` while it waited"
    looks $((number += 1))
    must_tell running 1
    must_tell offer "$(newest)"
    [ "$(number)" = 1 ] || die "$how: the version is $(number)"
  done
  : >"$test/current"
  asks 5 start "$(newest)"
  answers 5 taken
  rests
  must_tell last_result updated
  [ "$(sed -n 's/^before=//p' "$test/v/3/version")" = 1 ] || die "it was made from another version"
  page_says '{"version":"3","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}

# No byte can be written once the new version has the name, and that version does not start. `current` stays
# whole, and when there is room again everything runs, with nobody at the computer.
updater_brings_all_back_when_there_is_room_again() {
  keep=5
  talked
  run stop
  is 0
  code=0
  said="$(as_owner /usr/bin/env --ignore-signal=XFSZ "$script" start 2>&1 </dev/null)" || code=$?
  is 0
  publish 2
  looks 1
  touch "$at/orders/node-waits-2" "$at/orders/server-dies-2"
  rm -f "$at/orders/node-began"
  local one two
  one="$(pid updater)"
  asks 2 start "$(newest)"
  until_true test -e "$at/orders/node-began"
  two="$(worker)"
  prlimit --pid "$one" --fsize=0:unlimited
  prlimit --pid "$two" --fsize=0:unlimited
  rm "$at/orders/node-waits-2"
  it_ended() { ! runs "$two"; }
  until_true it_ended
  sleep 5
  [ "$(number)" = 2 ] || die "\`current\` holds '$(number)'"
  must_tell phase changing
  runs "$one" || die "the updater ended"
  prlimit --pid "$one" --fsize=unlimited:unlimited
  rests
  must_tell last_result wentBack
  must_tell running 1
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
  nothing_left || die "something still runs"
}

# Neither version starts. What kept them from it goes away, and nobody is there to type `start`.
updater_tries_again_what_did_not_start() {
  keep=5
  talked
  publish 2
  looks 1
  touch "$at/orders/node-refuses-1" "$at/orders/node-refuses-2"
  asks 2 start "$(newest)"
  until_true grep -q "Nothing starts" "$test/logs/updater.log"
  must_tell phase changing
  [ -z "$(pieces)" ] || die "something runs"
  rm "$at/orders/node-refuses-1"
  rests
  must_tell last_result wentBack
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  run stop
  is 0
}

# git waits for a server that says nothing, and what waits for git is killed. Nobody waits for that git: not
# the updater, and not `stop` when the updater is gone too.
updater_waits_for_no_fetch_of_a_killed_update() {
  talked
  publish 2
  looks 1
  local silent
  from_a_silent_server
  no_fetch() { [ -z "$(naming "FOLDBOTS_FETCH=$test")" ]; }
  asks 2 start "$(newest)"
  until_true test -e "$at/silent.asked"
  kill -KILL "$(worker)"
  patience=40
  rests
  must_tell last_problem interrupted
  no_fetch || die "the fetch still waits"
  rm "$at/silent.asked"
  asks 3 start "$(newest)"
  until_true test -e "$at/silent.asked"
  # shellcheck disable=SC2046 # PIDs, one per word.
  kill -KILL "$(pid updater)" "$(worker)" $(of_update) 2>/dev/null || true
  (as_owner "$script" stop) </dev/null >"$at/stopped" 2>&1 &
  local one=$!
  over() { ! runs "$one"; }
  until_true over
  wait "$one" || die "stop failed: $(cat "$at/stopped")"
  nothing_left || die "something still runs"
  # And one that waits is ended with everything else.
  run start
  is 0
  rm "$at/silent.asked"
  asks 4 start "$(newest)"
  until_true test -e "$at/silent.asked"
  (as_owner "$script" stop) </dev/null >"$at/stopped" 2>&1 &
  one=$!
  until_true over
  wait "$one" || die "stop failed: $(cat "$at/stopped")"
  nothing_left || die "something still runs after stop"
  kill "$silent"
}

# What is in the place of the clone leads to another repository of the owner's, by $1. Neither a look nor an
# update changes anything there.
asked_beside_a_repository() {
  local beside="$at/beside" before
  talked
  own_git clone -q "$at/published" "$beside"
  echo "changed, and in no commit" >"$beside/tag"
  echo "in no commit" >"$beside/notes"
  publish 2
  "$1" "$test/update/source" "$beside"
  before="$(whole "$beside")"
  looks 1
  [ "$before" = "$(whole "$beside")" ] || die "a look changed the other repository: $(diff <(echo "$before") <(whole "$beside"))"
  must_tell look_failed ""
  must_tell offer "$(newest)"
  rm -rf "$test/update/source"
  "$1" "$test/update/source" "$beside"
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  [ "$before" = "$(whole "$beside")" ] || die "the other repository changed: $(diff <(echo "$before") <(whole "$beside"))"
  must_tell last_result updated
  page_says "{\"version\":\"2\",$all_of_it"
  run stop
  is 0
}
updater_with_a_link_for_a_clone_stays_out_of_the_other_repository() { asked_beside_a_repository is_a_link; }
updater_with_a_link_for_git_stays_out_of_the_other_repository() { asked_beside_a_repository has_a_link_for_git; }
updater_with_a_file_for_git_stays_out_of_the_other_repository() { asked_beside_a_repository has_a_file_for_git; }
updater_with_a_shared_git_stays_out_of_the_other_repository() { asked_beside_a_repository shares_its_git; }
updater_with_a_link_in_git_stays_out_of_the_other_repository() { asked_beside_a_repository has_a_link_in_git; }

# The clone lost what is in it, and still says which commit it is at. No look and no update stays there.
updater_gets_past_a_broken_clone() {
  talked
  publish 2
  looks 1
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  publish 3
  emptied_objects
  looks 3
  must_tell look_failed ""
  must_tell offer "$(newest)"
  emptied_objects
  asks 4 start "$(newest)"
  answers 4 taken
  rests
  must_tell last_result updated
  page_says "{\"version\":\"3\",$all_of_it"
  run stop
  is 0
}

# Only git says that a clone is broken, and one that a signal ended says nothing.
updater_keeps_a_clone_that_nothing_says_is_broken() {
  talked
  publish 2
  looks 1
  local mark="$test/update/source/.git/the-same" order=1 ended
  touch "$mark"
  # The script calls git by its whole path, and the updater has to read it anew.
  printf '#!/bin/bash\ncase " $* " in *" $(cat "%s/orders/git-ends") "*) kill -TERM $$ ;; esac\nexec /usr/bin/git "$@"\n' "$at" >"$at/git"
  chmod 755 "$at/git"
  echo none >"$at/orders/git-ends"
  run stop
  is 0
  sed -i "s#/usr/bin/git #$at/git #" "$test/v/1/first-bot.sh"
  grep -qF "$at/git " "$test/v/1/first-bot.sh" || die "the case is another one"
  run start
  is 0
  publish 3
  mv "$at/published" "$at/away"
  for ended in none fsck; do
    echo "$ended" >"$at/orders/git-ends"
    looks $((order += 1))
    must_tell look_failed yes
    [ -e "$mark" ] || die "ended: $ended: the clone was made again"
  done
  mv "$at/away" "$at/published"
  emptied_objects
  echo fetch >"$at/orders/git-ends"
  looks $((order += 1))
  must_tell look_failed yes
  [ -e "$mark" ] || die "ended: fetch: the clone was made again"
  echo none >"$at/orders/git-ends"
  looks $((order += 1))
  must_tell look_failed ""
  must_tell offer "$(newest)"
  [ ! -e "$mark" ] || die "the broken one was not made again"
  run stop
  is 0
}

# What brings the update is killed while it deletes a clone that is of no use.
updater_killed_while_it_deletes_a_clone() {
  talked
  publish 2
  looks 1
  : >"$test/update/source/.git/HEAD"
  cat >"$at/path/rm" <<END
#!/bin/bash
for last; do :; done
case "\$last" in */update/source | */update/source.old) [ ! -e "\$last" ] || { touch "$at/orders/rm-began"; exec sleep 600; } ;; esac
exec /usr/bin/rm "\$@"
END
  chmod 755 "$at/path/rm"
  asks 2 start "$(newest)"
  until_true test -e "$at/orders/rm-began"
  /usr/bin/rm "$at/path/rm"
  # shellcheck disable=SC2046 # PIDs, one per word.
  kill -KILL $(comm -23 <(naming "FOLDBOTS_UPDATER=$test" | sort) <(pid updater | sort)) 2>/dev/null || true
  [ ! -e "$test/update/source" ] || die "half a clone is where the clone is"
  rests
  must_tell last_problem interrupted
  asks 3 start "$(newest)"
  answers 3 taken
  rests
  must_tell last_result updated
  [ ! -e "$test/update/source.old" ] || die "what was left of the clone is still there"
  run stop
  is 0
}

# --- `current`, and who may write it ------------------------------------------------------------------

# `status` and `link` are typed while the version changes, and `current` is lost just then. Were it written, the
# old version would have the name while the new one starts.
updater_changes_the_version_while_somebody_only_looks() {
  talked
  publish 2
  looks 1
  hold=renamed
  run stop
  is 0
  run start
  is 0
  hold=
  asks 2 start "$(newest)"
  until_true test -e "$test/update/held"
  run status
  says "Version 2"
  says "at work"
  run link
  is 1
  [ "$(number)" = 2 ] || die "who only looks wrote that version $(number) runs"
  rm "$test/current"
  run status
  says "does not say which version runs"
  run link
  is 1
  # The updater looks at it every ten seconds.
  sleep 12
  [ ! -e "$test/current" ] || die "without the lock somebody wrote that version $(number) runs"
  rm "$test/update/held"
  rests
  must_tell last_result updated
  must_tell running 2
  page_says "{\"version\":\"2\",$all_of_it"
  run restart-server
  is 0
  [ "$(number)" = 2 ] || die "the version is $(number)"
  run stop
  is 0
}

# `back` to the version from before there were versions, typed while the updater waits.
updater_waits_while_a_back_to_version_0_is_typed() {
  local held one
  held_at_the_version_from_before
  one="$(pid updater)"
  runs "$one" || die "no updater runs, so this proves nothing"
  asks 1 look
  answers 1 busy
  must_tell phase changing
  must_tell run_at ""
  sleep 12
  # When that `back` is killed, nobody else puts things right.
  runs "$one" || die "the updater left in the middle of it"
  [ ! -e "$test/current" ] || die "the updater wrote that version $(number) runs"
  rm "$test/update/held"
  wait "$held" || die "back failed: $(cat "$at/said")"
  it_is_back
  must_tell running 0
  updater_runs || die "no updater runs"
  looks 2
  must_tell offer "$(newest)"
  it_is_back
  asks 3 start "$(newest)"
  answers 3 taken
  # The one that `back` started stays at the same step.
  it_rests() { rm -f "$test/update/held"; tells phase idle; }
  until_true it_rests
  must_tell last_result updated
  page_says '{"version":"2","said":["a message of the owner"],"devices":[]}'
  run stop
  is 0
}
# The same, and what brings it back is killed. The updater ends it, with nobody at the computer.
updater_ends_a_back_to_version_0_that_was_killed() {
  local held
  held_at_the_version_from_before
  # shellcheck disable=SC2046 # PIDs, one per word.
  kill -KILL "$held" $(of_update) 2>/dev/null || true
  wait "$held" 2>/dev/null || true
  # It goes past the step again.
  it_rests() { rm -f "$test/update/held"; tells phase idle; }
  until_true it_rests
  it_is_back
  all_run
  must_tell running 0
  must_tell last_result ""
  updater_runs || die "no updater runs"
  run stop
  is 0
}

# Nobody knows which version runs, and a look is under way. `stop` needs no version, and says nothing false.
updater_is_stopped_with_no_whole_version() {
  talked
  publish 2
  looks 1
  local silent
  from_a_silent_server
  sed -i 's/^looked=.*/looked=2026-01-01T00:00:00Z/' "$test/update/state"
  asks 2 look
  until_true test -e "$at/silent.asked"
  : >"$test/current"
  mv "$test/v/1/version" "$at/away"
  run stop
  is 0
  nothing_left || die "something still runs"
  grep -qx "a message of the owner" "$test/v/1/central/said" || die "the version that ran is gone"
  [ ! -s "$test/current" ] || die "stop wrote that version $(number) runs"
  must_tell phase idle
  must_tell running 1
  must_tell offer "$(newest)"
  mv "$at/away" "$test/v/1/version"
  run start
  is 0
  page_says "{\"version\":\"1\",$all_of_it"
  # The same, and the look was killed: now it is `stop` that writes the end of it.
  rm "$at/silent.asked"
  sed -i 's/^looked=.*/looked=2026-01-01T00:00:00Z/' "$test/update/state"
  asks 3 look
  until_true test -e "$at/silent.asked"
  all_gone
  must_tell phase looking
  : >"$test/current"
  mv "$test/v/1/version" "$at/away"
  run stop
  is 0
  must_tell phase idle
  must_tell running 1
  must_tell offer "$(newest)"
  mv "$at/away" "$test/v/1/version"
  run stop
  is 0
  kill "$silent"
}

# --- With nobody at the computer ----------------------------------------------------------------------

# The state is whole, whenever somebody looks.
stays_whole() {
  while [ -d "$test" ] && [ ! -e "$at/orders/seen-enough" ]; do
    [ "$(sed -n '1p;/^phase=/p;/^order=/p;/^running=/p' "$test/update/state" | wc -l)" = 4 ] || { cp "$test/update/state" "$at/broken"; return; }
    sleep 0.05
  done &
}
# How many bytes process $1 can write to a file: 0, or unlimited. The files that there are stay as they are.
may_write() { prlimit --pid "$1" --fsize="$2":unlimited; }
# `start`, for a case where no byte can be written: the signal that says so is not to end what writes.
starts_for_a_full_disk() {
  run stop
  is 0
  code=0
  said="$(as_owner /usr/bin/env --ignore-signal=XFSZ "$script" start 2>&1 </dev/null)" || code=$?
  is 0
}

# The disk gets full at step $1 of an update that was asked for, when one before it failed already. With $2,
# what brings it is killed too. When there is room again it ends as in $3.
disk_full_at() {
  local step="$1" how="$2" end="$3" one two running
  hold="$step" keep=5
  talked
  starts_for_a_full_disk
  publish 2
  looks 1
  touch "$at/orders/build-fails"
  asks 2 start "$(newest)"
  # That one goes past the step.
  goes_on() { rm -f "$test/update/held"; tells last_result failed; }
  until_true goes_on
  must_tell failures 1
  rm -f "$at/orders/build-fails" "$test/update/held"
  asks 3 start "$(newest)"
  until_true test -e "$test/update/held"
  stays_whole
  two="$(worker)" running="$(pids 2>/dev/null || true)"
  for one in "$two" $(naming "FOLDBOTS_UPDATER=$test") $(of_update); do may_write "$one" 0 2>/dev/null || true; done
  [ "$how" != killed ] || kill -KILL "$two"
  rm "$test/update/held"
  it_ended() { ! runs "$two"; }
  until_true it_ended
  sleep 5
  must_tell order 3
  must_tell failures 1
  [ ! -e "$at/broken" ] || die "the state was: $(cat "$at/broken")"
  # There is room again.
  for one in $(naming "FOLDBOTS_UPDATER=$test") $(pieces); do may_write "$one" unlimited 2>/dev/null || true; done
  # Whoever puts it right goes past the step again.
  it_rests() { rm -f "$test/update/held"; tells phase idle; }
  until_true it_rests
  [ ! -e "$at/broken" ] || die "the state was: $(cat "$at/broken")"
  all_run
  updater_runs || die "no updater runs"
  must_tell order 3
  must_tell answer taken
  must_tell last_offer "$(newest)"
  must_tell last_result "$end"
  must_tell last_run_order 3
  must_tell running "$(number)"
  must_tell running_commit "$(sed -n 's/^commit=//p' "$test/v/$(number)/version")"
  if [ "$end" = updated ]; then
    must_tell failures ""
    page_says "{\"version\":\"2\",$all_of_it"
  else
    must_tell failures 2
    page_says "{\"version\":\"1\",$all_of_it"
  fi
  [ "$end" != failed ] || [ "$running" = "$(pids)" ] || die "something was started again before the change"
  touch "$at/orders/seen-enough"
  run stop
  is 0
  nothing_left || die "something still runs"
}
updater_disk_full_once_it_fetched() { disk_full_at fetched alive failed; }
updater_disk_full_once_it_checked() { disk_full_at checked alive failed; }
updater_disk_full_once_the_version_is_made() { disk_full_at made alive failed; }
updater_disk_full_once_everything_stopped() { disk_full_at stopped alive wentBack; }
updater_disk_full_once_the_data_are_copied() { disk_full_at copied alive wentBack; }
updater_disk_full_once_the_version_changed_its_name() { disk_full_at renamed alive updated; }
updater_disk_full_at_its_end() { disk_full_at changed alive updated; }
updater_disk_full_and_killed_once_it_fetched() { disk_full_at fetched killed failed; }
updater_disk_full_and_killed_once_it_checked() { disk_full_at checked killed failed; }
updater_disk_full_and_killed_once_the_version_is_made() { disk_full_at made killed failed; }
updater_disk_full_and_killed_once_everything_stopped() { disk_full_at stopped killed wentBack; }
updater_disk_full_and_killed_once_the_data_are_copied() { disk_full_at copied killed wentBack; }
updater_disk_full_and_killed_once_the_version_changed_its_name() { disk_full_at renamed killed updated; }
updater_disk_full_and_killed_at_its_end() { disk_full_at changed killed updated; }

# The state is empty, or gone, or cut in the middle, and nothing runs. Nobody knows what was being done, so
# what runs is looked at first, and the order that is there is not done again.
updater_begins_again_with_no_whole_state() {
  talked
  publish 2
  looks 1
  asks 2 leave "$(newest)"
  answers 2 taken
  local how number=2 one
  for how in empty gone cut; do
    asks $((number += 1)) start "$(own_git -C "$at/tree" rev-parse HEAD~)"
    answers "$number" offerGone
    # shellcheck disable=SC2046 # PIDs, one per word.
    kill -KILL $(pids)
    case "$how" in
      empty) : >"$test/update/state" ;;
      gone) rm "$test/update/state" ;;
      cut) head -c 40 "$test/update/state" >"$at/cut" && cp "$at/cut" "$test/update/state" ;;
    esac
    back_again() { tells phase idle && tells answer busy && [ -z "$(for one in $(pids); do runs "$one" || echo "$one"; done)" ]; }
    patience=60
    until_true back_again
    patience=300
    must_tell order "$number"
    must_tell answer busy
    must_tell running 1
    must_tell last_result ""
    page_says "{\"version\":\"1\",$all_of_it"
    updater_runs || die "$how: no updater runs"
  done
  # The way out for the owner when the numbers are stuck.
  run stop
  is 0
  rm "$test/update/asked" "$test/update/state"
  run start
  is 0
  must_tell order 0
  # One that would leave no number is still none. Any other is good, however far the service has counted.
  asks 999999999999999999 look
  sleep 2.5
  must_tell order 0
  asks 2000001 look
  answers 2000001 taken
  rests
  asks 3000002 look
  sleep 2.5
  must_tell order 2000001
  asks 2000002 look
  answers 2000002 tooSoon
  run stop
  is 0
}

# What the look found cannot be written, and a moment later there is room again. An update with no offer in the
# state would be one that the service cannot read, and so would be what is told of its end.
updater_begins_no_update_with_no_offer() {
  talked
  publish 2
  watches
  hold=fetched
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  local one=$!
  until_true test -e "$test/update/held"
  mkdir "$test/update/state.new"
  hold=
  rm "$test/update/held"
  until [ "$(cat "$test/update/step" 2>/dev/null)" = checked ] || ! runs "$one"; do :; done
  rmdir "$test/update/state.new"
  ! wait "$one" || die "an update began that the service cannot read"
  rests
  told_whole "after a write that failed"
  must_tell last_result ""
  [ "$(number)" = 1 ] || die "the version is $(number)"
  looks 1
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  run stop
  is 0
}

# What a killed command left has the lock for more than a minute, and meanwhile the service gives the order up.
updater_begins_nothing_that_was_given_up_meanwhile() {
  talked
  publish 2
  looks 1
  watches
  rm -f "$at/release"
  until_true flock -n "$test/lock" true
  (
    exec 9>>"$test/lock"
    flock 9
    # Nobody is this process.
    echo "back 999999999 " >"$test/lock"
    while [ ! -e "$at/release" ]; do sleep 0.1 9>&-; done
  ) &
  local one=$!
  until_true grep -qx "back 999999999 " "$test/lock"
  asks 2 start "$(newest)"
  sleep 5
  asks 3 leave "$(newest)"
  sleep 52
  touch "$at/release"
  wait "$one"
  answers 3 taken
  rests
  sleep 3
  told_whole "after a long wait"
  ! grep -q '^run_at=' "$at/orders/states" || die "an update began that the service had given up"
  must_tell order 3
  must_tell last_result ""
  must_tell left_at ""
  run stop
  is 0
}

# The state cannot be written. What was asked for is not begun, and not tried without end.
updater_begins_nothing_it_cannot_write_down() {
  talked
  publish 2
  looks 1
  local state began
  state="$(cat "$test/update/state")"
  mkdir "$test/update/state.new"
  rm -f "$at/orders/build-began" "$test/update/step"
  asks 2 start "$(newest)"
  # Who had the lock while the case looked.
  local until=$((SECONDS + 25))
  while [ "$SECONDS" -lt "$until" ]; do cat "$test/lock" 2>/dev/null; sleep 0.05; done | grep -a app | sort -u >"$at/tries" || true
  [ "$state" = "$(cat "$test/update/state")" ] || die "the state changed"
  [ ! -e "$at/orders/build-began" ] && [ ! -e "$test/update/step" ] || die "it begins an update that is not written down"
  began="$(wc -l <"$at/tries")"
  [ "$began" -le 4 ] || die "it tried $began times in 25 seconds"
  rmdir "$test/update/state.new"
  answers 2 taken
  rests
  must_tell last_result updated
  run stop
  is 0
}

# Nobody typed `stop`, and a part is gone. Everything is started again, but not again and again.
updater_starts_again_what_is_gone() {
  talked
  local before
  before="$(told_of order)"
  kill -KILL "$(pid server)"
  back_again() { runs "$(pid server)" && tells phase idle && [ -e "$test/update/raised" ]; }
  until_true back_again
  all_run
  page_says "{\"version\":\"1\",$all_of_it"
  must_tell order "$before"
  must_tell last_result ""
  must_tell run_at ""
  updater_runs || die "no updater runs"
  # A second time in the same five minutes it waits.
  kill -KILL "$(pid server)"
  sleep 40
  ! runs "$(pid server)" || die "it starts it again and again"
  touch -d '10 minutes ago' "$test/update/raised"
  until_true back_again
  # What the owner stopped stays so.
  run stop
  is 0
  sleep 3
  nothing_left || die "something still runs"
}

# The updater starts everything again, and somebody types `start` meanwhile. That one waits for it.
updater_is_waited_for_when_it_puts_things_right() {
  talked
  touch "$at/orders/node-waits-1"
  rm -f "$at/orders/node-began"
  kill -KILL "$(pid server)"
  until_true test -e "$at/orders/node-began"
  (as_owner "$script" start) </dev/null >"$at/started" 2>&1 &
  local one=$!
  sleep 9
  runs "$one" || die "start did not wait: $(cat "$at/started")"
  rm "$at/orders/node-waits-1"
  ! wait "$one" || die "it started everything a second time"
  grep -q "The test is running already" "$at/started" || die "it says: $(cat "$at/started")"
  all_run
  run stop
  is 0
}

# Nothing starts, and it goes on so: the times between two tries get longer.
updater_does_not_try_without_end() {
  talked
  publish 2
  looks 1
  touch "$at/orders/node-refuses-1" "$at/orders/node-refuses-2"
  asks 2 start "$(newest)"
  until_true grep -q "Nothing starts" "$test/logs/updater.log"
  sleep 80
  local tries
  tries="$(grep -c "Nothing starts" "$test/logs/updater.log")"
  [ "$tries" -ge 2 ] && [ "$tries" -le 4 ] || die "it tried $tries times"
  must_tell phase changing
  run stop
  is 0
  nothing_left || die "something still runs"
}

# The file that says that version 0 is there is lost. What was said in it, $1, has to stay when the updater
# deletes the old versions.
keeps_version_0() {
  local said
  said="$(cat "$test/central/said" "$test/engine/thread")"
  [ "$said" = "$1" ] || die "the case is another one: $said"
  until_true grep -q '^sweep ' "$test/lock"
  until_true flock -n "$test/lock" true
  [ "$said" = "$(cat "$test/central/said" "$test/engine/thread" 2>&1)" ] || die "the updater deleted what was said in version 0"
  run stop
  is 0
}
updater_keeps_version_0_with_its_file_lost_after_a_back() {
  keep=20
  from_before_versions
  run back --yes
  is 0
  echo "said after back" >>"$test/central/said"
  rm "$test/central.json"
  publish 3
  looks 1
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_result updated
  page_says '{"version":"3","said":["a message of the owner","said after back"],"devices":[]}'
  keeps_version_0 $'a message of the owner\nsaid after back\na thread'
}
updater_keeps_version_0_with_its_file_lost_after_a_setup() {
  keep=20
  talked
  run stop
  is 0
  as_before_versions
  run start
  is 0
  run stop
  is 0
  rm "$test/central.json"
  run setup
  is 0
  run start
  is 0
  keeps_version_0 $'a message of the owner\na thread'
}

# T3 Code runs what it finds outside the walls. The updater brings the test up again once, and not again and
# again: nobody may be there to see it.
updater_does_not_run_a_program_of_the_owner_again_and_again() {
  talked
  local ran
  touch "$at/orders/finds-claudeAgent"
  kill -KILL "$(pid server)"
  until_true grep -q "Nothing starts" "$test/logs/updater.log"
  ran="$(wc -l <"$at/orders/engine-ran-with")"
  # The second try would come after thirty seconds.
  sleep 45
  [ "$ran" = "$(wc -l <"$at/orders/engine-ran-with")" ] || die "T3 Code ran again, and what it finds with it"
  updater_runs || die "the updater ended"
  must_tell phase changing
  run status
  says "Nothing starts it again but you"
  rm "$at/orders/finds-claudeAgent"
  run start
  is 0
  must_tell phase idle
  page_says "{\"version\":\"1\",$all_of_it"
  run status
  hides "Nothing starts it again but you"
  # And from now on it does again what it did.
  kill -KILL "$(pid server)"
  rm -f "$test/update/raised"
  back_again() { runs "$(pid server)" && tells phase idle && [ -e "$test/update/raised" ]; }
  until_true back_again
  run stop
  is 0
}

# The service wrote a `start`, and nobody was there to read it. Days later nobody expects it to begin.
updater_begins_no_old_order() {
  talked
  publish 2
  looks 1
  local when number=1
  rm -f "$at/orders/build-began"
  for when in '11 minutes ago' '3 days ago' '11 minutes'; do
    run stop
    is 0
    asks $((number += 1)) start "$(newest)"
    touch -d "$when" "$test/update/asked"
    run start
    is 0
    answers "$number" busy
    rests
    [ "$(number)" = 1 ] && [ ! -e "$at/orders/build-began" ] || die "$when: it began"
    must_tell last_result ""
    must_tell offer "$(newest)"
  done
  # An old look does no harm, and an old `leave` neither.
  sed -i 's/^looked=.*/looked=2026-01-01T00:00:00Z/' "$test/update/state"
  writes 5 look
  touch -d '3 days ago' "$test/update/asked.new"
  mv -fT "$test/update/asked.new" "$test/update/asked"
  answers 5 taken
  rests
  # One of some minutes ago is what the owner waits for.
  run stop
  is 0
  asks 6 start "$(newest)"
  touch -d '8 minutes ago' "$test/update/asked"
  run start
  is 0
  answers 6 taken
  rests
  must_tell last_result updated
  run stop
  is 0
}

# The process that does an order waits for the lock, and meanwhile the updater answers the order, and then a
# `leave`. A typed `update` that looks opens this window for an instant: here the case has the lock.
updater_gives_an_order_one_answer() {
  talked
  publish 2
  looks 1
  local how number=1 one two
  rm -f "$at/orders/build-began"
  phase_is() {
    (
      flock 7
      sed "s/^phase=.*/phase=$1/" "$test/update/state" >"$test/update/state.case"
      chmod 600 "$test/update/state.case"
      mv -fT "$test/update/state.case" "$test/update/state"
    ) 7>>"$test/update/state.lock"
  }
  waits() { [ -n "$(waiting)" ]; }
  # The updater's own process: a second one of the same script, whose parent is the updater.
  waiting() { ps -o pid= --ppid "$(pid updater)" | tr -d ' ' | while read -r two; do ! grep -qzxF updater "/proc/$two/cmdline" 2>/dev/null || echo "$two"; done; }
  for how in "it gets the lock" "it gets no lock"; do
    rm -f "$at/release"
    until_true flock -n "$test/lock" true
    (
      exec 9>>"$test/lock"
      flock 9
      echo "update $BASHPID " >"$test/lock"
      while [ ! -e "$at/release" ]; do sleep 0.1 9>&-; done
    ) &
    one=$!
    until_true grep -qx "update $one " "$test/lock"
    asks $((number += 1)) start "$(newest)"
    until_true waits
    phase_is looking
    answers "$number" busy
    asks $((number += 1)) leave "$(newest)"
    answers "$number" taken
    phase_is idle
    [ "$how" = "it gets no lock" ] || touch "$at/release"
    # It waits five seconds for the lock.
    has_ended() { [ -z "$(waiting)" ]; }
    until_true has_ended
    touch "$at/release"
    wait "$one"
    sleep 2
    must_tell order "$number"
    must_tell answer taken
    must_tell last_result ""
    must_tell phase idle
    [ "$(number)" = 1 ] && [ ! -e "$at/orders/build-began" ] || die "$how: an order that was answered begins"
  done
  run stop
  is 0
}

# `back` has the phase `changing` too, and is no update that could be left.
updater_answers_while_a_back_is_typed() {
  talked
  publish 2
  run update --yes
  is 0
  local one
  hold=closed
  (as_owner "$script" back --yes) </dev/null >"$at/said" 2>&1 &
  one=$!
  until_true test -e "$test/update/held"
  must_tell phase changing
  must_tell run_at ""
  asks 1 look
  answers 1 busy
  asks 2 start "$(newest)"
  answers 2 busy
  asks 3 leave "$(newest)"
  answers 3 taken
  hold=
  rm "$test/update/held"
  wait "$one" || die "back failed: $(cat "$at/said")"
  must_tell phase idle
  must_tell running 1
  must_tell order 3
  run stop
  is 0
}

# Nobody wrote down when the commit was made, as for a setup from a folder with no git.
updater_says_when_it_was_set_up_when_no_commit_says_more() {
  talked
  sed -i '/^made=/d' "$test/v/1/version"
  looks 1
  must_tell running_made "$(date -u -d "@$(stat -c %Y "$test/v/1/central.json")" +%Y-%m-%dT%H:%M:%SZ)"
  run stop
  is 0
}

# What builds ends as a program does on a busy computer: its environment goes first, and it has its files and
# its port for a while more. Whoever ends it waits for that.
updater_leaves_nothing_that_still_ends() {
  run setup
  is 0
  slow_to_end "$at/slow"
  local slow
  (exec setsid env -i "FOLDBOTS_UPDATE=$test" "$at/slow" "$page") &
  slow=$!
  until_true has_a_door "$page"
  run stop
  is 0
  ! has_a_door "$page" || die "stop says that nothing is left, and what built has its port"
  wait "$slow" 2>/dev/null || true
}

# git waits for a server that says nothing. Every order has its answer in the time that the page says.
updater_answers_while_git_waits() {
  talked
  publish 2
  looks 1
  local silent offer
  offer="$(newest)"
  from_a_silent_server
  # Less than the minute in which git gives up, and enough for a slow computer.
  patience=45
  sed -i 's/^looked=.*/looked=2026-01-01T00:00:00Z/' "$test/update/state"
  asks 2 look
  until_true test -e "$at/silent.asked"
  answers 2 taken
  asks 3 start "$offer"
  answers 3 busy
  asks 4 look
  answers 4 taken
  asks 5 leave "$offer"
  answers 5 taken
  must_tell phase looking
  run stop
  is 0
  must_tell phase idle
  must_tell look_failed ""
  must_tell offer "$offer"
  run start
  is 0
  rm "$at/silent.asked"
  asks 6 start "$offer"
  until_true test -e "$at/silent.asked"
  answers 6 taken
  asks 7 look
  answers 7 updateOpen
  asks 8 leave "$offer"
  answers 8 taken
  must_tell phase idle
  must_tell left_run_order 6
  must_tell left_order 8
  must_tell failures ""
  run stop
  is 0
  nothing_left || die "something still runs"
  kill "$silent"
}

# A signal comes after the state was written, and before the script knows that it was.
updater_hears_a_signal_at_any_moment() {
  printf '#!/bin/bash\n/usr/bin/mv "$@" || exit\ncase "$*" in *update/state) ! grep -qE "^phase=(looking|fetching)" "${@: -1}" || sleep 2 ;; esac\n' >"$at/path/mv"
  chmod 755 "$at/path/mv"
  talked
  publish 2
  asks 1 look
  until_true tells phase looking
  run stop
  is 0
  must_tell phase idle
  must_tell look_failed ""
  run start
  is 0
  looks 2
  asks 3 start "$(newest)"
  until_true tells phase fetching
  asks 4 leave "$(newest)"
  answers 4 taken
  rests
  must_tell left_order 4
  must_tell last_result ""
  must_tell failures ""
  # The same on the computer, with Ctrl-C.
  local one
  (as_owner "$script" update --yes) </dev/null >"$at/said" 2>&1 &
  one=$!
  until_true tells phase fetching
  kill -INT "$one"
  ! wait "$one" || die "an update that was left says that it is well"
  must_tell phase idle
  must_tell left_order ""
  [ -n "$(told_of left_at)" ] || die "it was not left: $(cat "$test/update/state")"
  must_tell failures ""
  # What brings it is asked to leave, and dies before it writes that.
  rm "$at/path/mv"
  holds_the_build
  asks 5 start "$(newest)"
  until_true test -e "$at/orders/build-began"
  one="$(worker)"
  kill -STOP "$one"
  asks 6 leave "$(newest)"
  sleep 3
  # shellcheck disable=SC2046 # PIDs, one per word.
  kill -KILL "$one" $(of_update) 2>/dev/null || true
  answers 6 taken
  must_tell left_order 6
  must_tell last_result ""
  must_tell failures ""
  # And \`stop\` is no leave.
  rm -f "$at/orders/build-began"
  asks 7 start "$(newest)"
  until_true test -e "$at/orders/build-began"
  run stop
  is 0
  must_tell phase idle
  must_tell last_result failed
  must_tell last_problem interrupted
  nothing_left || die "something still runs"
}

# How the last update ended, and its log, stay until another one ends or begins.
updater_keeps_how_the_last_one_ended() {
  talked
  publish 2
  looks 1
  touch "$at/orders/build-fails"
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_problem cannotBuild
  local ended log
  ended="$(grep -E '^(last_|failures)' "$test/update/state")" log="$(cat "$test/logs/update.log")"
  is_kept() { [ "$ended" = "$(grep -E '^(last_|failures)' "$test/update/state")" ] || die "$1: the state says: $(cat "$test/update/state")"; }
  [ -n "$log" ] || die "the log is empty"
  mv "$at/published" "$at/away"
  looks 3
  mv "$at/away" "$at/published"
  must_tell look_failed yes
  is_kept "a look"
  [ "$log" = "$(cat "$test/logs/update.log")" ] || die "a look changed the log of the last update"
  rm "$at/orders/build-fails" "$at/orders/build-began"
  holds_the_build
  asks 4 start "$(newest)"
  until_true test -e "$at/orders/build-began"
  is_kept "an update that began"
  asks 5 leave "$(newest)"
  answers 5 taken
  is_kept "an update that was left"
  rm "$at/orders/build-waits"
  asks 6 start "$(newest)"
  answers 6 taken
  rests
  must_tell last_result updated
  # Going back fails: what was offered and how the last one ended are said of the version that runs still.
  publish 3
  looks 7
  ended="$(grep -E '^(last_|offer)' "$test/update/state")"
  touch "$at/orders/node-refuses-1"
  run back --yes
  is 1
  must_tell running 2
  [ "$ended" = "$(grep -E '^(last_|offer)' "$test/update/state")" ] || die "a back that failed changed the state: $(cat "$test/update/state")"
  run stop
  is 0
}

# There is one updater. A second one goes, and so does that of a version that runs no more.
updater_leaves_when_it_is_not_the_one() {
  talked
  local one two
  one="$(pid updater)"
  (as_owner "$script" updater) </dev/null >"$at/second" 2>&1 &
  two=$!
  second_ended() { ! runs "$two"; }
  patience=20
  until_true second_ended
  runs "$one" || die "the first one ended"
  patience=300
  publish 2
  run update --yes
  is 0
  one="$(pid updater)"
  echo 1 >"$test/current"
  first_ended() { ! runs "$one"; }
  patience=30
  until_true first_ended
  patience=300
  echo 2 >"$test/current"
  run stop
  is 0
}

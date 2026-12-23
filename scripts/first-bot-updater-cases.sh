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
  while [ -d "$test" ] && [ ! -e "$at/orders/seen-enough" ]; do
    cat "$test/update/state" 2>/dev/null || true
    sleep 0.05
  done >>"$at/orders/states" &
}
# Whether each line that was ever in the state is one the page has, and the phases came in the order $1. One
# that was very short may have been missed.
watched() {
  local time='[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9]{2}:[0-9]{2}:[0-9]{2}Z' phase left="$1 " strange
  touch "$at/orders/seen-enough"
  strange="$(grep -vE -e "^(since|running_made|looked|offer_made|last_at)=$time\$" -e '^(order|running|more_changes|failures)=[0-9]+$' \
    -e '^(running_commit|offer|last_offer)=[0-9a-f]{40}$' -e '^phase=(idle|looking|fetching|building|changing)$' -e '^(format=1|look_failed=yes)$' \
    -e '^answer=(taken|offerGone|needsComputer|updateOpen|tooLate|tooSoon|busy)$' -e '^needs_computer=(failedThreeTimes|needsAnswer|historyChanged)$' \
    -e '^last_result=(updated|failed|wentBack)$' -e '^last_problem=(noRoom|networkLost|cannotBuild|interrupted|historyChanged|needsComputer)$' \
    -e '^change[123]=([^/]|[[:alnum:]]/)+$' "$at/orders/states" | sort -u)" || true
  [ -z "$strange" ] || die "the state held: $strange"
  for phase in $(sed -n 's/^phase=//p' "$at/orders/states" | uniq); do
    case "$left" in *"$phase "*) left="${left#*"$phase "}" ;; *) die "the phases were: $(sed -n 's/^phase=//p' "$at/orders/states" | uniq | tr '\n' ' ')" ;; esac
  done
}

# --- The cases --------------------------------------------------------------------------------------

updater_brings_what_a_file_asks_for() {
  talked
  watches
  updater_runs || die "start brought up no updater"
  must_tell running 1
  must_tell order 0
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
  asks 3 leave "$(own_git -C "$at/tree" rev-parse HEAD~)"
  answers 3 offerGone
  must_tell phase building
  asks 4 leave "$offer"
  answers 4 taken
  must_tell phase idle
  must_tell offer "$offer"
  must_tell last_result ""
  must_tell failures ""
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
  mv "$at/published" "$at/away"
  cp -R "$at/away" "$at/published"
  rm "$at/published/HEAD"
  mkfifo "$at/published/HEAD"
  asks 1 look
  until_true tells phase looking
  run restart-server
  is 0
  rests
  must_tell look_failed yes
  must_tell last_result ""
  sed -i 's/^looked=.*/looked=2026-01-01T00:00:00Z/' "$test/update/state"
  asks 2 look
  until_true tells phase looking
  run stop
  is 0
  must_tell phase idle
  nothing_left || die "something still runs"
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
  must_tell last_result ""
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
  must_tell running 3
  page_says "{\"version\":\"3\",$all_of_it"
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
  # The offer is taken back, and the history is another one.
  publish 4
  offer="$(newest)"
  looks 9
  must_tell needs_computer ""
  own_git -C "$at/tree" reset -q --hard "$first"
  publish other
  fails 10 historyChanged 1
  must_tell needs_computer historyChanged
  # Nor is one offered that does not come after what runs.
  own_git -C "$at/tree" checkout -q --orphan alone
  publish alone
  looks 11
  must_tell offer "$(newest)"
  must_tell needs_computer historyChanged
  asks 12 start "$(newest)"
  answers 12 needsComputer
  # A look that gets no answer leaves the offer.
  mv "$at/published" "$at/away"
  looks 13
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
  # The offer has the sentences $2, $3 and $4, and $5 more, when the file is $1.
  offers() {
    order=$((order + 1))
    changes "$1"
    publish "$((order + 1))"
    looks "$order"
    must_tell offer "$(newest)"
    must_tell change1 "${2-}"
    must_tell change2 "${3-}"
    must_tell change3 "${4-}"
    must_tell more_changes "${5:-0}"
  }
  offers '["Nova.", "Já está."]' Nova.
  offers '["Um.","Dois.","Um.","Três.","Quatro.","Já está.","Cinco."]' Um. Dois. Três. 2
  offers "[\"$long\", \"Uma \\\\ barra, \\\"aspas\\\" & um \$(touch $at/ran | cat).\"]"
  offers "[\"$long\", \"Uma \\\\ barra, \\\"aspas\\\" & \$(id) \`id\` * %s.\"]" "$long" "Uma \\ barra, \"aspas\" & \$(id) \`id\` * %s."
  offers "[\"Boa.\", \"${long}a\"]"
  offers '["Boa.", "Em /home/planted/arquivo."]'
  offers '["Boa.", "Veja https://example.invalid."]'
  offers '["Boa.",]'
  offers '["Boa." "Outra."]'
  offers '["Boa.", 7]'
  offers '{"a": "Boa."}'
  offers '["Boa.", "Com \u0041."]'
  offers $'["Boa.", "Duas\nlinhas."]'
  offers $'["Boa.", "\xff."]'
  offers '["Boa."] x'
  offers '["Boa."'
  offers ''
  offers "[\"Boa.\"$(printf '%070000d' 0 | tr 0 ' ')]"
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
  a_repository_above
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
  looks 1
  touch "$at/orders/build-fails"
  asks 2 start "$(newest)"
  answers 2 taken
  rests
  must_tell last_problem cannotBuild
  is_kept "a build that fails"
  rm "$at/orders/build-fails"
  # The page's service says that it listens, and dies a moment later.
  touch "$at/orders/server-dies-2"
  asks 3 start "$(newest)"
  answers 3 taken
  rests
  must_tell last_result wentBack
  must_tell running 1
  all_run
  is_kept "a page that dies"
  # The updater that is there now had its time to delete what is old.
  sleep $((keep + 5))
  is_kept "a while later"
  rm "$at/orders/server-dies-2"
  asks 4 start "$(newest)"
  answers 4 taken
  rests
  must_tell last_result updated
  must_tell running 4
  is_kept "just after an update"
  they_went() { [ "$(cd "$test/v" && echo *)" = "1 4" ]; }
  until_true they_went
  page_says '{"version":"2","said":["a message of the owner"],"devices":[]}'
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
    looks $((number += 1))
    must_tell running 1
    must_tell offer "$(newest)"
    [ "$(number)" = 1 ] || die "$how: the version is $(number)"
  done
  : >"$test/current"
  asks 3 start "$(newest)"
  answers 3 taken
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
  until_true grep -q "Nothing starts after an update" "$test/logs/updater.log"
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

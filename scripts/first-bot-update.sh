# shellcheck shell=bash
# shellcheck disable=SC2154,SC2119,SC2120 # What scripts/first-bot.sh and first-bot-updater.sh set.
# The part of scripts/first-bot.sh that changes the version: `update` and `back`.
#
# An update has two halves. While it prepares, everything runs and nothing that runs is touched: it fetches
# into a clone of its own, builds there, and puts the new version beside the one that runs. Then it changes:
# it stops everything, gives the new version a copy of the data, and starts it. The new programs never open
# the old data, so if they do not start, the old version starts again as it was.
#
# Wherever it is killed, `current` names a whole version, and `start` starts that one. In the last steps that
# is the new one, which `trial` names until its page's service listened once: if it does not start, `start`
# goes back.
#
# One version's script calls another's by two commands, and these are a promise between versions:
#   version-make N    makes version N from the repository this script is in, by the answers of the last setup
#   version-start N   starts version N with its updater, and makes it the one that runs. It fails with nothing
#                     of the version left running
# Both get the test folder in FOLDBOTS_TEST and an environment with nothing of the owner's in it, and answer
# with an exit status: 0, 3 for "this needs an answer that only `setup` asks", or another for a failure.
#
# Every step is written down in the state that docs/update-files.md tells of: see first-bot-updater.sh.

updates="$folder/update"
source="$updates/source"
# What an update runs carries this, and never MARK: to stop the test is not to stop its update.
BUILD="FOLDBOTS_UPDATE=$folder"
# And what its git carries, which can wait long for a server.
FETCH="FOLDBOTS_FETCH=$folder"

# Says which step ended, for `status` and for the tests, which kill it there.
step() {
  [ "$command" = update ] || [ "$command" = back ] || [ -n "${FOLDBOTS_UPDATE-}" ] || return 0
  say "$1" 2>/dev/null >"$updates/step" || true
  # Once: whoever puts right what was killed here goes through the same steps.
  { [ "${FOLDBOTS_TEST_HOLD-}" = "$1" ] && [ ! -e "$updates/held" ]; } || return 0
  touch "$updates/held"
  while [ -e "$updates/held" ]; do sleep 0.2; done
}

# --- What it knows of itself ------------------------------------------------------------------------

# From where versions come, and what a build needs and has no environment to learn it from. Only the owner
# changes it, here on the computer.
known() { sed -n "s/^$1=//p" "$updates/from" 2>/dev/null || true; }

# The address that is fetched, for the one a checkout has: by https, with no name and no password in it. So
# an update needs no key of the owner's. Nothing, for an address that has no such form.
address_of() {
  case "$1" in
    https://*) sed -E 's#^https://[^/@]*@#https://#' <<<"$1" ;;
    /*) say "$1" ;;
    # The port of an SSH address says nothing of where https is, so one with a port has no such form.
    ssh://*) sed -nE 's#^ssh://git@([A-Za-z0-9.-]+)/([^/].*)$#https://\1/\2#p' <<<"$1" ;;
    *) sed -nE 's#^git@([A-Za-z0-9.-]+):([^/].*)$#https://\1/\2#p' <<<"$1" ;;
  esac
}

note_source() {
  local address branch
  mkdir -p "$updates"
  address="$(known address)" branch="$(known branch)"
  [ -n "$address" ] ||
    address="$(address_of "${FOLDBOTS_TEST_SOURCE:-$([ ! -e "$root/.git" ] || read_git "$root" config --get remote.origin.url || true)}")"
  write "$updates/from" <<END
address=$address
branch=${branch:-main}
mise=$(type -P mise || true)
tools=$HOME
home=$home
upstream=$upstream
END
  if [ -n "$address" ]; then
    say "\`update\` gets newer versions from $address, branch ${branch:-main}."
  else
    say "\`update\` has no address to get newer versions from. Write one that begins with https:// after \"address=\" in $updates/from"
  fi
}

# Whether $1 is a mise that runs. It is asked with nothing of the owner's.
is_mise() {
  [ -x "$1" ] && env -i PATH=/usr/bin:/bin HOME="$updates/home" timeout 60 "$1" --version </dev/null >/dev/null 2>&1
}

# The mise that was written down may have moved since, or was a wrong one. Then the one on PATH takes its place.
find_mise() {
  local now rest
  ! is_mise "$(known mise)" || return 0
  now="$(type -P mise)" && is_mise "$now" || return 0
  rest="$(grep -v '^mise=' "$updates/from")"
  printf '%s\nmise=%s\n' "$rest" "$now" | write "$updates/from"
}

dated() { say "$(fact date)${1:+ (${1:0:7})}"; }

show_version() {
  local commit
  if [ "$version" = 0 ]; then
    say "Version: from before there were versions"
  else
    commit="$(fact commit)"
    say "Version $version: of $(dated "$commit")$([ -z "$(fact changed)" ] || say ", with changes that are in no commit")"
  fi
  ! is_lost "$version" || say_lost "$version"
  # Whoever holds the lock wrote what it is.
  if locked && [[ "$(cat "$folder/lock")" = update\ * ]]; then
    say "An update$([[ "$(cat "$folder/lock")" != *\ app ]] || say " that was asked for in the app") is at work. The last step it ended: $(cat "$updates/step" 2>/dev/null || say none)"
  fi
}

# --- Running what may take long ---------------------------------------------------------------------

# The group of processes that this script waits for, and whether a signal came meanwhile.
child='' heard=''

# Where the words go of what takes long. A look has a log of its own: that of the last update is where `status`
# sends the owner.
log_of=update

# Runs a command with its words in the log, and gives its status. It has a group of its own, so a key on the
# terminal does not reach it, and this script hears signals while it waits. Give it to `if` or `||`: a function it runs goes on after
# a command in it that failed, so each looks for that itself.
heed() {
  local code
  set -m
  { set +m; "$@"; } </dev/null >>"$folder/logs/$log_of.log" 2>&1 &
  child=$!
  set +m
  while :; do
    heard='' code=0
    wait "$child" || code=$?
    [ -n "$heard" ] || break
  done
  child=
  return "$code"
}

# Runs a command of the script $1, of any version.
of_version() {
  local script="$1" mise tools
  shift
  mise="$(known mise)" tools="$(known tools)"
  # HOME is an empty folder of this test, so a build finds no settings of the owner's there, and mise has a
  # settings folder of its own. The tools are the owner's: they are what `setup` builds with. With them comes
  # what is in the owner's Cargo folder, its `config.toml` too: that one does count in a build. mise trusts
  # the settings of this one folder, for this one run, and what it writes down it writes here.
  exec env -i "$BUILD" FOLDBOTS_TEST="$folder" FOLDBOTS_TEST_HOME="$(known home)" FOLDBOTS_TEST_UPSTREAM="$(known upstream)" \
    ${FOLDBOTS_TEST_HOLD:+FOLDBOTS_TEST_HOLD="$FOLDBOTS_TEST_HOLD"} ${FOLDBOTS_TEST_KEEP:+FOLDBOTS_TEST_KEEP="$FOLDBOTS_TEST_KEEP"} \
    HOME="$updates/home" PATH="${mise:+$(dirname -- "$mise"):}/usr/bin:/bin" LANG=C.UTF-8 \
    CARGO_HOME="$tools/.cargo" RUSTUP_HOME="$tools/.rustup" CARGO_TARGET_DIR="$updates/target" \
    GIT_CONFIG_NOSYSTEM=1 MISE_DATA_DIR="$tools/.local/share/mise" MISE_CONFIG_DIR="$updates/mise/config" \
    MISE_STATE_DIR="$updates/mise/state" MISE_CACHE_DIR="$updates/mise/cache" \
    GIT_CEILING_DIRECTORIES="$updates" MISE_CEILING_PATHS="$updates" MISE_TRUSTED_CONFIG_PATHS="$source" \
    "$BASH" "$script" "$@"
}

# --- The two commands between versions --------------------------------------------------------------

version_make() {
  local before room
  [[ "$1" =~ ^[1-9][0-9]{0,2}$ ]] || { usage >&2; exit 2; }
  need_folder
  before="$(current)" || exit 1
  use_version "$before"
  name="$(remembered name)" model="$(remembered model)" login="$(remembered login)"
  [ -n "$name" ] && [ -n "$model" ] && [ -n "$login" ] && [ -n "$page_port" ] && [ -n "$engine_port" ] || exit 3
  called_at="$(outside_address)"
  # One that the owner put in by hand is an answer from now on.
  [ "$(remembered outside_address)" = "$called_at" ] || keep_address "$called_at" || exit 1
  # The version that runs looked at this by its own number, which can be less than what this one needs. Its script
  # takes what fails here for a build that failed, unless the state has the reason by then.
  room="$(lacks_room)"
  [ -z "$room" ] || nothing_changed noRoom "There is not enough room on the disk: $room MB more are needed."
  make_version "$1" "$before"
}

version_start() {
  [[ "$1" =~ ^(0|[1-9][0-9]{0,2})$ ]] || { usage >&2; exit 2; }
  need_folder
  is_whole "$1" || fail "There is no version $1."
  use_version "$1"
  may_start
  trap 'cut_short 130' INT TERM HUP PIPE
  trap 'cut_short "$?"' EXIT
  start_pieces
  # Its page's service said that it listens. One that cannot go on, such as over data it does not take, ends
  # right after, and that is a start that failed.
  sleep 1
  still_up engine node server
  it_ran
  rm -f -- "$updates/trial"
  trap - INT TERM HUP PIPE EXIT
  start_updater
}

# --- A version that never ran yet -------------------------------------------------------------------

# Whether the version in use is one that an update began to start, and nobody knows yet if it does. One that ran
# has what was said in it, and nothing goes back from it but `back`.
on_trial() { [ "$version" != 0 ] && [ ! -e "$here/ran" ] && [ "$(cat -- "$updates/trial" 2>/dev/null)" = "$version" ]; }

# Starts the version that `current` names, by its own script. One that is on trial gets one try: if it does
# not start, the version from before it does. It fails if neither does, or if there is no other.
bring_up() {
  local before
  before="$(fact before)"
  ! heed of_version "$(script_of "$version")" version-start "$version" || return 0
  on_trial && [ -n "$before" ] && is_whole "$before" || return 1
  say "It did not start. Going back to the version from before..."
  set_current "$before" || return 1
  rm -f -- "$updates/trial"
  heed of_version "$(script_of "$before")" version-start "$before" || return 1
  say "The version from before runs again. No conversation was lost."
}

# For a `start` after an update that was killed in its last steps.
start_on_trial() {
  trap 'let_go' INT TERM HUP PIPE
  say "The last update was cut off while it changed to version $version. Starting that version..."
  bring_up ||
    fail "Nothing runs, and every conversation is there. Why is in $folder/logs/update.log. When it is cured: $ME start"
  now_uses
  settle
  exec 9>&-
  exec "$BASH" "$(script_of "$version")" link
}

now_uses() {
  local now
  now="$(current)" || exit 1
  use_version "$now"
}

# A `start` that was told to end while another version's script starts things: that one stops them.
let_go() {
  trap '' INT TERM HUP PIPE
  if [ -n "$child" ]; then
    kill -TERM -- "-$child" 2>/dev/null || true
    wait "$child" 2>/dev/null || true
  fi
  say "Start did not finish. What had started is stopped." >&2 2>/dev/null || true
  exit 130
}

# --- update -----------------------------------------------------------------------------------------

# The room that an update asks for, in MB, and about twice what it was seen to take: the first one, which
# builds from nothing, and each one after it.
FIRST_BUILD=6000
NEXT_BUILD=2000

# git in the clone, by https alone, but for a repository on this computer that a test names.
in_source() {
  # shellcheck disable=SC2034 # plain_git reads it.
  local git_has=("$FETCH")
  write_git "$source" -c core.hooksPath=/dev/null -c credential.helper= -c protocol.allow=never \
    -c protocol.https.allow=always -c protocol.file.allow=always -c http.lowSpeedLimit=1000 -c http.lowSpeedTime=60 "$@"
}

# Whether what is in the place of the clone is a clone of this script's, and all of it is there. git makes no
# link in a repository, and no file that sends it to another one. With one of these it would act on that other.
is_our_clone() {
  [ ! -L "$source" ] && [ -d "$source/.git" ] && [ ! -e "$source/.git/commondir" ] &&
    [ -z "$(find "$source/.git" -type l -print -quit)" ] && in_source rev-parse --git-dir >/dev/null 2>&1
}

make_clone() { drop_source && plain_git init -q -- "$source"; }

fetch() {
  local code=0 broken=0
  if is_our_clone; then
    # A git that was killed leaves its locks, and none is at work: this script has the test's lock.
    find "$source/.git" -name '*.lock' -type f -delete
  else
    make_clone || return 1
  fi
  fetch_once "$@" || code=$?
  # One that a signal ended says nothing of the clone, and neither does an fsck.
  if [ "$code" = 0 ] || [ "$code" -gt 128 ]; then return "$code"; fi
  in_source fsck --no-progress --no-dangling || broken=$?
  if [ "$broken" = 0 ] || [ "$broken" -gt 128 ]; then return "$code"; fi
  echo "The clone in $source is broken. It is made again."
  make_clone && fetch_once "$@"
}
fetch_once() { in_source fetch -q --no-tags --no-write-fetch-head -- "$1" "+refs/heads/$2:refs/remotes/new"; }

# Ends an update that changed nothing. $1 is why, in a word of docs/update-files.md, and $2 in a sentence.
nothing_changed() {
  read_state
  case "${state[phase]}" in fetching | building) update_ended failed "$1" ;; esac
  fail "$2 Nothing changed: everything goes on as it was."
}

# In one step, so that what a death in the middle leaves is not taken for a clone.
drop_source() {
  rm -rf -- "${updates:?}/source.old"
  if [ -e "$source" ] || [ -L "$source" ]; then mv -T -- "$source" "$updates/source.old" || return 1; fi
  rm -rf -- "${updates:?}/source.old"
}

# The room that is missing on the disk for an update, in MB. Nothing, when there is enough.
lacks_room() {
  local need="$FIRST_BUILD" data free
  # Not by the build's folder: a build that failed leaves one too, with little in it. And one from before the page
  # was made with Flutter, which brings the fonts, has none of what that takes.
  [ ! -e "$updates/built" ] || [ ! -d "$source/.cache/fallback-fonts" ] || need="$NEXT_BUILD"
  data="$(du -smc -- "$here/central" "$here/engine" | tail -n 1 | cut -f1)"
  free="$(df --output=avail -B1M -- "$folder" | tail -n 1 | tr -d ' ')"
  need=$((need + data))
  [ "$free" -ge "$need" ] || say "$((need - free))"
}

# An update, or a look, that is told to end while nothing changed yet. $1 is `left` when the owner said so to
# this very update here, `app` when it was in the app, and else `interrupted`. A signal can come between a
# write and the reading of it, so the file is what counts.
called_off() {
  trap '' INT TERM HUP PIPE USR1
  [ -z "$child" ] || kill -TERM -- "-$child" 2>/dev/null || true
  end_all "$BUILD"
  drop_halves
  read_state
  case "$1/${state[phase]}" in
    # It found nothing out, and that is not the same as a look that got no answer.
    */looking) note_state phase=idle || true ;;
    left/fetching | left/building) update_left ;;
    app/fetching | app/building) update_left app ;;
    */fetching | */building) update_ended failed interrupted ;;
  esac
  say "The update was ended before it changed anything. Everything goes on as it was."
  exit 130
}

# With no wall a bot has the owner's own home, and is known by the launcher's label.
at_work() {
  local label=()
  ! no_wall || label=(-e "FOLDBOTS_LAUNCH_LABEL=$(as_words "$folder")")
  grep -qazx -e "$bot_homes" "${label[@]}" /proc/[0-9]*/environ 2>/dev/null
}

# $1 is what to ask. With no terminal, only --yes is a yes.
confirm() {
  local answer="$yes"
  [ -z "$answer" ] || return 0
  [ -t 0 ] || fail "Nothing was done. With no terminal to ask on, say it with: $ME $command --yes"
  read -r -p "$1 Type yes: " answer || true
  [ "$answer" = yes ] || fail "Nothing was done."
}

# Asks for the newest version, and writes down what it is: the offer. Then $commit and $date are of it, and
# $barred says why it cannot be brought, if it cannot. $commit is empty when nothing is newer. What is in "$@"
# goes to the state in the same write that says that the look began.
commit='' date='' barred=''
look() {
  local address branch running log_of=look log="$folder/logs/look.log"
  address="$(known address)" branch="$(known branch)" commit='' date='' barred=''
  note_state phase=looking "$@" ||
    fail "Nothing was done: $updates/state could not be written. Is the disk full?"
  : >"$log"
  [[ "$address" =~ ^(https:/)?/[^[:cntrl:]]+$ ]] || {
    note_state phase=idle looked="$(stamp)" look_failed=yes || true
    nothing_changed networkLost "There is no address to get a newer version from. Write one that begins with https:// after \"address=\" in $updates/from."
  }
  heed fetch "$address" "$branch" || {
    note_state phase=idle looked="$(stamp)" look_failed=yes || true
    last_lines look 5 >&2
    nothing_changed networkLost "It could not be fetched from $address into $source. git's own words are above."
  }
  step fetched
  commit="$(in_source rev-parse -q --verify refs/remotes/new)"
  date="$(in_source show -s --format=%cs "$commit")"
  running="$(fact commit)"
  if [ "$running" = "$commit" ]; then
    commit=
  elif ! comes_after "$running" "$commit"; then
    barred="The version at $address, of $date (${commit:0:7}), does not come after the one that runs, ${running:0:7}. Either this test was set up from work that is not there, or the history there was written again. If you do not know why, look before you go on. To go on with what is in this folder, when setup refuses it too: $ANEW"
    note_offer "$commit" historyChanged
    return
  elif ! in_source cat-file -e "$commit:scripts/first-bot-update.sh" 2>>"$log"; then
    barred="The version at $address, of $date (${commit:0:7}), is from before \`update\` was there."
  fi
  if [ -n "$commit" ] && [ -z "$barred" ]; then
    note_offer "$commit"
  else
    note_state phase=idle looked="$(stamp)" look_failed= "${NO_OFFER[@]}" || true
  fi
}

# Whether commit $2 is $1 or comes after it. Of a version whose commit nobody knows, every commit does.
comes_after() { [ -z "$1" ] || in_source merge-base --is-ancestor "$1" "$2" 2>>"$folder/logs/$log_of.log"; }

update() {
  local room running
  need_set_up
  mkdir -p "$updates/home"
  [ -n "$(known address)" ] || note_source
  note_typed || true
  # What an update that was killed left comes to its end first: a version that never ran is none to go back to.
  trap let_go INT TERM HUP PIPE
  mend || fail "The last update was cut off while it changed the version, and nothing starts now. Every conversation is there. Why is in $folder/logs/update.log. When it is cured: $ME start"
  if [ "$(script_of "$version")" != "$self" ]; then
    trap - INT TERM HUP PIPE
    exec 9>&-
    exec "$BASH" "$(script_of "$version")" update ${typed[@]+"${typed[@]}"}
  fi
  # An SSH connection that drops ends it too, until the yes.
  trap 'called_off left' INT HUP PIPE
  trap 'called_off app' USR1
  trap 'called_off interrupted' TERM
  drop_halves

  say "Looking for a newer version..."
  look
  [ -z "$barred" ] || nothing_changed historyChanged "$barred"
  running="$(fact commit)"
  if [ -z "$commit" ]; then
    say "You have the newest version, of $(dated "$running")."
    # In a shell of its own, since it ends with what does not run.
    if (need_all) 2>&1; then say "It runs."; fi
    return
  fi
  room="$(lacks_room)"
  [ -z "$room" ] || nothing_changed noRoom "There is not enough room on the disk: $room MB more are needed."
  step checked

  if [ "$version" = 0 ]; then
    say "There is a newer version, of $date (${commit:0:7}). What runs is from before there were versions."
  else
    say "There is a newer version, of $date (${commit:0:7}). The one that runs is of $(dated "$running")."
  fi
  say "It is prepared while everything runs, which takes some minutes. Then everything stops, and starts again with every conversation."
  ! at_work || say "The bot is at work, or was in the last two minutes. What it does when the new version is ready stops in the middle. An answer that it was writing goes on by itself after that. If it waits for a permission, what it was doing ends there and does not go on. A question still waits for you. A message that it had not begun to answer waits until you write another one."
  confirm "Update?"

  # From here on it goes on by itself when the connection drops, though its words reach nobody.
  trap 'heard=yes' HUP PIPE
  say() { printf '%s\n' "$*" 2>/dev/null || true; }
  say "Preparing the new version. If you close this, it goes on. To end it: Ctrl-C, or $ME stop"
  update_begins || nothing_changed noRoom "$updates/state could not be written. Is the disk full?"
  : >"$folder/logs/update.log"
  bring
  say "Updated: version $new, of $date (${commit:0:7}). It started. Whether it still runs: $ME status. A page that is open connects by itself; load it again to get the new page."
  now_uses
  say_limits
  say "To go back to the one from before: $ME back"
}

# Brings the version of $commit, all the way. The phase is `fetching` already.
bring() {
  local code=0 log="$folder/logs/update.log"
  old="$version"
  mkdir -p "$folder/v"
  heed check_out "$commit" || {
    # A clone that a power cut broke would fail for ever.
    drop_source || true
    nothing_changed cannotBuild "The files of the new version could not be written. Run it once more: $ME update. Why is in $log."
  }
  note_state phase=building || nothing_changed noRoom "$updates/state could not be written. Is the disk full?"
  new="$(next_version)" || exit 1
  find_mise || true
  heed prepare "$new" || code=$?
  if [ "$code" != 0 ] || ! is_whole "$new"; then
    drop_halves
    [ "$code" != 3 ] || nothing_changed needsComputer "The new version needs an answer that only setup asks. Take it by hand: git pull, and then $ME stop, setup and start."
    last_lines update 25 >&2
    nothing_changed cannotBuild "The new version could not be built. The last lines are above, and all of them in $log."
  fi
  : >"$updates/built" || true
  step made
  change
}

check_out() {
  in_source checkout -q --force --detach "$1" &&
    in_source clean -ffdxq -e node_modules -e .cache
}

# The build runs after everything else on this computer. It does not have the lock: what a killed update
# leaves of it holds nobody up, and the next command ends it.
prepare() {
  exec 9>&-
  renice -n 19 -p "$BASHPID" >/dev/null
  of_version "$source/scripts/first-bot.sh" version-make "$1"
}

# --- The change, forward and back -------------------------------------------------------------------

# The version that runs when a change begins, and the one it changes to.
old='' new=''

# From here to the end of the change no signal ends this script, and an error that nothing looks for goes
# back too. The handlers do something, since what this starts would inherit a signal that is ignored. The
# state says it first: if it cannot, nothing changes, since nobody could put right an update that was cut off.
change_begins() {
  trap 'heard=yes; say "It is changing the version now, and goes on to its end. That is some minutes at most."' INT TERM
  trap 'heard=yes' HUP PIPE USR1
  note_state phase=changing || {
    drop_halves
    nothing_changed noRoom "$updates/state could not be written. Is the disk full?"
  }
  trap 'go_back "The change of version failed."' EXIT
  say "Stopping everything..."
  heed stop_all || go_back "Something of the version that ran did not stop."
  step stopped
}

change_ends() { trap - EXIT; }

change() {
  change_begins
  say "Copying the conversations..."
  heed copy_data "$old" "$new" || go_back "The conversations could not be copied."
  step copied
  say "$new" | write "$updates/trial"
  to_disk "$updates/trial" "$updates"
  say "Starting the new version..."
  heed of_version "$(script_of "$new")" version-start "$new" || go_back "The new version did not start."
  change_ends
  step changed
  update_ended updated
}

# Brings the version that ran back, as it was, and says why.
go_back() {
  local lost="no conversation was lost."
  trap - EXIT
  heed stop_all || true
  if [ "$(current)" = "$new" ]; then
    # Its page's service may have listened, so what is in it is kept until the next update.
    set_current "$old" ||
      fail "$1 The version from before could not take its place again. Nothing runs now. Both are whole, with their conversations. When there is room: $ME start"
    lost="no conversation from before the change was lost. What was said in the other one, if anything, is in $(folder_of "$new") until the next update."
  elif [ "$command" = update ]; then
    rm -rf --one-file-system -- "${folder:?}/v/${new:?}"
  fi
  rm -f -- "$updates/trial"
  last_lines update 15 >&2 2>/dev/null || true
  heed of_version "$(script_of "$old")" version-start "$old" ||
    fail "$1 The version that ran before did not start again either. It is whole, with every conversation. Why is in $folder/logs/update.log. When it is cured: $ME start"
  if [ "$command" = update ]; then update_ended wentBack; else note_state phase=idle || true; fi
  fail "$1 So the version from before runs again, and $lost Why is above, and in $folder/logs/update.log"
}

# --- back -------------------------------------------------------------------------------------------

# Takes every device out of the list of version $1, by that version's own program. It runs alone for that, at
# a port that nobody was told: at its own a device could come in before it is off the list, and one that was
# removed since would be on it again.
close_devices() {
  use_version "$1"
  sed -E 's/^(  "listen": "127\.0\.0\.1:)[0-9]+",$/\10",/' "$here/central.json" | write "$here/closed.json"
  grep -qxF '  "listen": "127.0.0.1:0",' "$here/closed.json" || return 1
  launch server HOME="$here/central" "$here/bin/foldbots-server" --config "$here/closed.json"
  within 60 told_or_ended server '^listening on ' || return 1
  (apart HOME="$here/central" "$here/bin/foldbots-server" remove --all --config "$here/closed.json") >/dev/null || return 1
  stop_piece server
  rm -f -- "$here/closed.json"
  none_marked
}

back() {
  need_set_up
  old="$version"
  new="$(fact before)"
  called_at="$(outside_address)"
  { [ "$old" != 0 ] && [ -n "$new" ] && is_whole "$new"; } ||
    fail "There is no version to go back to. Nothing was done."
  mkdir -p "$updates/home"
  show_version
  say "Going back to the version from before it, with the conversations as they were at the change."
  say "This loses every message, answer and notice since then, and every bot made or changed in the app since then."
  say "What the bots did in their folders stays, so the files can be ahead of the conversation."
  say "Every device goes out, and needs a new link."
  trap 'fail "Nothing was done."' INT TERM
  confirm "Go back?"
  say() { printf '%s\n' "$*" 2>/dev/null || true; }
  : >"$folder/logs/update.log"
  note_typed || true
  change_begins
  say "Taking every device out..."
  heed close_devices "$new" || go_back "The devices could not be taken out of the version from before."
  step closed
  # Its own script can be from before there was an address to keep.
  put_address "$(folder_of "$new")/central.json" "$called_at" || go_back "The address for other devices could not be written."
  say "Starting the version from before..."
  heed of_version "$(script_of "$new")" version-start "$new" || go_back "The version from before did not start."
  change_ends
  # What was offered to the version that ran is not for this one, and goes here.
  note_state phase=idle || true
  say "Went back. What you left is kept until the next update is done, which brings the newest version again."
  # The version from before would not write down a `stop`, nor say that this is on.
  if unit_is_ours && ! grep -q '^autostart()' "$(script_of "$new")"; then
    remove_unit
    say "The version you went back to is from before \`autostart\`, so FoldBots does not start by itself any more. After the next update: $ME autostart"
  fi
  trap - INT TERM HUP PIPE
  exec 9>&-
  exec "$BASH" "$(script_of "$new")" link
}

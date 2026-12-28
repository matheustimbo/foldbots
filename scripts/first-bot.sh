#!/usr/bin/env bash
# The first bot, on its owner's own computer: puts together a separate T3 Code, the node service and
# the central service in one test folder, starts and stops them, and deletes them.
# docs/first-bot.md is the page the owner follows. scripts/first-bot-check.sh tests this script with
# stand-ins, and scripts/first-bot-rehearsal.sh runs the whole path. The rest of it is in two more files:
# scripts/first-bot-update.sh is `update` and `back`, and scripts/first-bot-updater.sh the process that
# brings an update when a file asks for it. Each version has a copy of the three.
#
# What it holds to:
# - Everything it writes is in the test folder, mode 0700, and in this repository's build folders.
# - Of the owner's home it looks at three things: the kind, owner and mode of the Claude Code login's
#   file, which it never opens; the project the owner names, which it copies; and the names and modes of
#   the folders at the top, to say which ones the app does not show. It looks for a file with a login's
#   name in that project and in the folders above it, to refuse it.
# - It runs the owner's shells once, with their startup files, to learn where they look for programs: no
#   bot made in the app may work there. See `path_of`.
# - T3 Code runs with a home of its own and a search path with no provider in it. With the owner's it
#   would start the installed Claude Code, not confined, to ask what it is. `wrap_engine` and
#   `start_engine` close the ways to it. `start` looks afterwards whether it found one all the same:
#   that tells, and does not prevent.
# - No secret is printed, logged or put on a command line. T3 Code prints a pairing token when it
#   starts, so what it prints passes `engine_words` first. The code of a link is printed once, to the
#   terminal, because the owner opens it.
# - Every process it starts carries MARK in its environment, or a mark of the updater or of an update, and
#   only those are ever ended.
# - A bot has a wall around it, unless the owner says `setup --no-wall`, here on the computer. Nothing else takes
#   it away: neither a computer where a wall cannot be, nor an update. See `choose_wall`. With no wall this script
#   still holds to all of the above, and a bot to none of it: Claude Code then uses the owner's home as in a terminal.
# - Outside of the test folder and the build folders it writes one thing, when the owner asks with
#   `autostart`: a unit of their own systemd. It holds no secret, and `autostart off` and `clean` take it away.
set +x
set -euo pipefail
umask 077
owners_lc_all="${LC_ALL-}"
export LC_ALL=C.UTF-8

self="$(realpath -- "${BASH_SOURCE[0]}")"
root="$(dirname -- "$(dirname -- "$self")")"
ME="scripts/first-bot.sh"

usage() {
  cat <<'END'
usage: scripts/first-bot.sh COMMAND

  setup            prepare the test folder, and ask three things
  start            start everything, and print a link that lets one device in
  link             print another link
  restart-server   restart the service the page talks to, and nothing else
  address          show the address that other devices call. address https://... sets it, address none drops it
  update           get a newer version, prepare it while everything runs, and change to it
  back             go back to the version from before the last update
  status           what runs, and the last lines of each log
  autostart        have the test start by itself with the computer. autostart off undoes it
  stop             stop everything, and look that nothing is left
  clean            stop, show what is in the test folder, ask, and delete it

Each answer of setup may come as a flag or a variable, and then it is not asked:
  --project FOLDER   FOLDBOTS_TEST_PROJECT   what the bot works on: a copy of it
  --name NAME        FOLDBOTS_TEST_NAME      the bot's name
  --model MODEL      FOLDBOTS_TEST_MODEL     claude-opus-5-6 or claude-sonnet-5-6
  --login FOLDER     FOLDBOTS_TEST_LOGIN     where Claude Code keeps its login (~/.claude)
  --claude FILE      FOLDBOTS_TEST_CLAUDE    the Claude Code program (the one on PATH)
  --no-wall          FOLDBOTS_TEST_NO_WALL=1 setup: no wall around the bots. They can then do all that you can
  --yes              setup: take every default. update, back and clean: do not ask

  FOLDBOTS_TEST               the test folder (~/foldbots-test)
  FOLDBOTS_TEST_PAGE_PORT     the page's port (5180)
  FOLDBOTS_TEST_ENGINE_PORT   T3 Code's port (4773)

For the rehearsal and the tests alone: FOLDBOTS_TEST_HOME (the owner's home), FOLDBOTS_TEST_UPSTREAM
(a model server on this computer), FOLDBOTS_TEST_BUILT (programs that are built already),
FOLDBOTS_TEST_SOURCE (a repository on this computer, where update looks), FOLDBOTS_TEST_HOLD (a step of
update that waits to be killed), FOLDBOTS_TEST_KEEP (after how many seconds old versions go),
FOLDBOTS_TEST_BWRAP (what setup tries in the place of bubblewrap: no bot runs with it).
END
}

say() { printf '%s\n' "$*"; }
fail() {
  printf '%s\n' "$*" >&2
  exit 1
}

# --- What is asked for ------------------------------------------------------------------------------

command="${1:-}"
[ "$#" -eq 0 ] || shift
typed=("$@")
# The two commands of one version's script for another's: see first-bot-update.sh.
asked=
case "$command" in
  version-make | version-start) asked="${1:-}"; set -- ;;
  address) [ "$#" -le 1 ] || { usage >&2; exit 2; }; asked="${1:-}"; set -- ;;
  autostart) [ "$#" -le 1 ] && [[ "${1:-off}" = off ]] || { usage >&2; exit 2; }; asked="${1:-}"; set -- ;;
esac
project="${FOLDBOTS_TEST_PROJECT-}"
name="${FOLDBOTS_TEST_NAME-}"
name_given="${FOLDBOTS_TEST_NAME+yes}"
model="${FOLDBOTS_TEST_MODEL-}"
login="${FOLDBOTS_TEST_LOGIN-}"
program="${FOLDBOTS_TEST_CLAUDE-}"
yes=
# Whether this very `setup` was told to have no wall, and whether the test has none: `none`, or empty.
no_wall_asked='' wall=''
# The address that other devices call. Only `address` changes it, and each new version gets it.
called_at=
while [ "$#" -gt 0 ]; do
  case "$1" in
    --yes) yes=yes; shift; continue ;;
    --no-wall) [ "$command" = setup ] || { usage >&2; exit 2; }; no_wall_asked=yes; shift; continue ;;
    --project | --name | --model | --login | --claude) [ "$#" -ge 2 ] || { usage >&2; exit 2; } ;;
    *) usage >&2; exit 2 ;;
  esac
  case "$1" in
    --project) project="$2" ;;
    --name) name="$2" name_given=yes ;;
    --model) model="$2" ;;
    --login) login="$2" ;;
    --claude) program="$2" ;;
  esac
  shift 2
done

home="${FOLDBOTS_TEST_HOME:-${HOME:?this needs HOME}}"
upstream="${FOLDBOTS_TEST_UPSTREAM:-https://api.anthropic.com}"
built="${FOLDBOTS_TEST_BUILT:-}"
page_port="${FOLDBOTS_TEST_PAGE_PORT:-}"
engine_port="${FOLDBOTS_TEST_ENGINE_PORT:-}"
folder="${FOLDBOTS_TEST:-$home/foldbots-test}"
[[ "$folder" = /* ]] || fail "The test folder must be a whole path, and \"$folder\" is not one."
# As it resolves, whether it is there or not: the services take no path with a link in it.
folder="$(realpath -m -- "$folder")"

BOT=lia
MARK="FOLDBOTS_FIRST_BOT=$folder"
# The one file that says this script made the folder. It holds the answers of setup too.
marker="$folder/made-by-first-bot"
# The updater carries this one, so that what it runs can stop the test without ending itself.
UPDATER="FOLDBOTS_UPDATER=$folder"
PIECES="engine node server"

title() {
  case "$1" in
    engine) echo "T3 Code" ;;
    node) echo "the node service" ;;
    server) echo "the page's service" ;;
    updater) echo "the updater" ;;
  esac
}

# --- The test folder --------------------------------------------------------------------------------

remembered() { sed -n "s/^$1=//p" "$marker"; }

# Whether this script made the folder, at this very path: a copy of one is not one.
is_ours() { [ -f "$marker" ] && [ ! -L "$marker" ] && [ -O "$marker" ] && [ "$(remembered folder)" = "$folder" ]; }

# Whether the test has no wall. Only what `setup` wrote down says so.
no_wall() { [ "$wall" = none ]; }
say_wall() { ! no_wall || say "No wall: any bot, and any device that you let in, can do on this computer what your user can."; }
# Where T3 Code may run no Claude Code by itself.
outside() { if no_wall; then say "beside the bots' own"; else say "outside the bot's walls"; fi; }

need_folder() {
  is_ours || {
    [ -e "$folder" ] && fail "$folder is not a test folder that this script made. Nothing in it was touched."
    fail "There is no test folder at $folder yet. Make it first: $ME setup"
  }
}

# Text as it is safe to show, though a bot wrote it: whole characters, and none that drives a
# terminal, neither the controls of 7 bits nor those of 8, U+0080 to U+009F.
shown() {
  { iconv -c -f UTF-8 -t UTF-8 || true; } | tr -d '\000-\010\013-\037\177' | LC_ALL=C sed 's/\xc2[\x80-\x9f]//g'
}

need_set_up() {
  local now
  need_folder
  now="$(current)" || exit 1
  is_whole "$now" || not_whole
  use_version "$now"
}

# Why nothing can go on, when no version is whole. A setup that did not end left nothing that anybody said.
not_whole() {
  local left
  ! lost_its_file 0 ||
    fail "$folder/central.json is lost, and without it this test cannot run. Every conversation is still there, and nothing was changed. Set the test up again, and it starts with all of them: $ME setup"
  left="$(left_behind)"
  [ -z "$left" ] ||
    fail "Files of this test are lost, and without them it cannot run. Nothing was changed. You can set it up again, but it starts without what was said in $left. That stays there: only \`clean\` deletes it. To set it up: $ME setup"
  fail "The setup of $folder did not end. Run it again: $ME setup"
}

# --- Versions ---------------------------------------------------------------------------------------

# A version is a folder, v/<number>, whole: its programs, its page, its files, this script, and data of its
# own (`central` and `engine`). `version` is written last, so a folder without it is a half one. The file
# `current` names the version that runs, and to change version is to rename that one file into place. Shared
# by all of them: the bot's folder, the copy of Claude Code, keys, logs and what runs now.
#
# Version 0 is a test that was set up before there were versions. It is the test folder itself, and there is
# no `current`.
version='' here=''

# The number of the version that runs. It only reads, and says nothing of a `current` that is lost: a command
# without the lock can come in the middle of a change. Who has the lock writes it again, in `take_lock`.
current() {
  local now=''
  [ ! -e "$folder/current" ] || now="$(cat -- "$folder/current")"
  if [[ "$now" =~ ^[1-9][0-9]{0,2}$ ]] && is_whole "$now"; then say "$now"; return 0; fi
  now="$(last_that_ran)"
  # With no `current`, that is version 0 or a test whose first setup did not end, unless another one ran since.
  if [ ! -e "$folder/current" ] && [ "${now:-0}" = 0 ]; then say 0; return 0; fi
  [ -n "$now" ] || now="$(highest)"
  if [ -z "$now" ]; then
    # These two need no version, and then it is this script that acts.
    case "$command" in stop | clean) say 0 && return 0 ;; esac
    fail "$folder/current does not say which version runs, and no whole version is in $folder/v. Nothing was done."
  fi
  say "$now"
}

# Whether `current` does not name version $1, which was taken for the one that runs.
is_lost() {
  if [ -e "$folder/current" ]; then [ "$(cat -- "$folder/current")" != "$1" ]; else [ "$1" != 0 ]; fi
}
say_lost() { say "$folder/current does not say which version runs. Version $1 is taken: the one that ran last, or the newest one when none did."; }

# The version that ran last, by when its start ended well. Nothing, when none did.
last_that_ran() {
  local at one last='' newest=''
  for at in "$folder"/ran "$folder"/v/*/ran; do
    [ -e "$at" ] || continue
    if [ "$at" = "$folder/ran" ]; then one=0; else one="${at%/ran}" one="${one##*/}"; fi
    is_whole "$one" || lost_its_file "$one" || continue
    if [ -z "$newest" ] || [ "$at" -nt "$newest" ]; then newest="$at" last="$one"; fi
  done
  say "$last"
}
# For `status`, `started` says in which boot the test last started well, and by its time when.
it_ran() {
  touch -- "$here/ran" || true
  boot_id >"$folder/started" 2>/dev/null || true
}

highest() {
  local at last=0
  for at in "$folder"/v/*/version; do
    at="${at%/version}" at="${at##*/}"
    if [[ "$at" =~ ^[1-9][0-9]*$ ]] && [ "$at" -gt "$last" ]; then last="$at"; fi
  done
  [ "$last" = 0 ] || say "$last"
}

folder_of() { if [ "$1" = 0 ]; then say "$folder"; else say "$folder/v/$1"; fi; }
is_whole() { if [ "$1" = 0 ]; then [ -f "$folder/central.json" ]; else [ -f "$folder/v/$1/version" ]; fi; }
has_words() { [ -n "$(ls -A -- "$(folder_of "$1")/central" 2>/dev/null)" ]; }
# Whether version $1 is version 0 with all that was said in it, and only lost the file that says that it is
# whole. It stays the one in use, and `setup` takes its data along: every program there is comes after it. Of
# another version that lost its file nobody knows which programs come after it.
lost_its_file() { [ "$1" = 0 ] && ! is_whole 0 && has_words 0 && [ -d "$folder/engine" ]; }
# Where something was said that a setup does not take along, when it takes the data of version $1, or of none.
left_behind() {
  local at all=''
  [ -n "${1-}" ] || is_whole 0 || ! has_words 0 || all=", $folder"
  for at in "$folder"/v/*; do is_whole "${at##*/}" || ! has_words "${at##*/}" || all+=", $at"; done
  say "${all:2}"
}
script_of() { if [ "$1" = 0 ]; then say "$self"; else say "$folder/v/$1/first-bot.sh"; fi; }

# What was written down of the version in use: before, commit, date, made, changed, page_port, engine_port.
fact() { if [ "$version" = 0 ]; then remembered "$1"; else sed -n "s/^$1=//p" "$here/version"; fi; }

use_version() {
  version="$1"
  here="$(folder_of "$1")"
  page_port="$(fact page_port)"
  engine_port="$(fact engine_port)"
}

# Makes version $1 the one that runs. It is on the disk before this returns, and so is all it names. On a
# disk that is full `current` stays as it was, and this fails. `say` may not tell, so it is not used here.
set_current() {
  [ "$(cat -- "$folder/current" 2>/dev/null || echo 0)" != "$1" ] || return 0
  if [ "$1" = 0 ]; then
    # With no `current`, what ran last tells, and until version 0 has started that is another one.
    { touch -- "$folder/ran" && to_disk "$folder/ran" && rm -f -- "$folder/current"; } || return 1
  else
    { printf '%s\n' "$1" >"$folder/current.new" && to_disk "$folder/current.new" &&
      mv -fT -- "$folder/current.new" "$folder/current"; } || {
      printf '%s\n' "$folder/current could not be written. Is the disk full?" >&2 || true
      return 1
    }
  fi
  to_disk "$folder"
}

# Puts what is named on the disk: a file, or the names in a folder. Ubuntu 26.04's own `sync` writes out the
# whole computer for each, which takes seconds while something else writes. It has GNU's beside it, which asks for
# what is named alone. Where there is no such name, `sync` is GNU's, or is slow and does more.
SYNC="$(type -P gnusync || say sync)"
to_disk() { "$SYNC" -- "$@"; }
flush() { find "$1" \( -type f -o -type d \) -exec "$SYNC" -- {} +; }

# The number of the next version. A number that is in use is never given again.
next_version() {
  local at last=0
  for at in "$folder"/v/*; do
    at="${at##*/}"
    if [[ "$at" =~ ^[1-9][0-9]*$ ]] && [ "$at" -gt "$last" ]; then last="$at"; fi
  done
  # The path of a socket has room for three digits.
  [ "$last" -lt 999 ] || fail "This test had 999 versions, and there is no number for another."
  say "$((last + 1))"
}

# Gives version $2 a copy of the data of version $1, whose programs have ended. The original is only read.
copy_data() {
  local part from to
  from="$(folder_of "$1")" to="$(folder_of "$2")"
  for part in central engine; do
    rm -rf -- "${to:?}/${part:?}.new"
    cp -a --reflink=auto -- "$from/$part" "$to/$part.new" || return 1
    # Where the page's service says that it runs, which is of the one that ran.
    [ "$part" != central ] || rm -rf -- "${to:?}/${part:?}.new/.local" "${to:?}/${part:?}.new/control.sock"
    flush "$to/$part.new" || return 1
    rm -rf -- "${to:?}/${part:?}"
    mv -T -- "$to/$part.new" "$to/$part" || return 1
  done
  to_disk "$to"
}

# Deletes what a setup or an update that did not end left of a version. That one never got the data, so there is
# nothing in it that anybody said. The one in use, and one with data, stay even when they do not look whole.
drop_halves() {
  local at number
  for at in "$folder"/v/*; do
    number="${at##*/}"
    if [ "$number" = "$version" ] || [ -n "$(ls -A -- "$at/central" 2>/dev/null)" ]; then continue; fi
    if is_whole "$number" && [ "$number" -lt "${version:-0}" ]; then continue; fi
    rm -rf --one-file-system -- "${at:?}"
  done
}

# Deletes the versions that nothing leads to any more: the whole ones that are older than the one in use, but
# for the one that `back` goes to. A newer one is what a `back` left, with all that was said in it. It gets
# old, and goes, with the next update that ends well.
drop_old() {
  local at number before part
  before="$(fact before)"
  for at in "$folder"/v/*; do
    number="${at##*/}"
    if [ "$number" = "$version" ] || [ "$number" = "$before" ]; then continue; fi
    if ! is_whole "$number" || [ "$number" -gt "$version" ]; then continue; fi
    rm -rf --one-file-system -- "${at:?}"
  done
  [ "$version" != 0 ] && [ "$before" != 0 ] || return 0
  # When what says that version 0 is there is lost, nobody knows whether another version has what was said in it.
  is_whole 0 || ! has_words 0 || return 0
  # First what says that version 0 is there, and then what was said, or a death in the middle keeps the rest.
  for part in central.json central ran node.json policy.json bin web engine-program engine-tools engine; do
    rm -rf --one-file-system -- "${folder:?}/${part:?}"
  done
}

# Gives the command to the script of the version that runs, unless this is it: a checkout can be older or
# newer than what runs, and would start, stop or show something else.
hand_over() {
  local now script
  is_ours || return 0
  now="$(current)" || exit 1
  script="$(script_of "$now")"
  [ "$script" != "$self" ] || return 0
  [ "$command" != address ] || grep -q '^outside_address()' "$script" ||
    fail "The version that runs is from before \`address\`. Nothing was done. Get a newer one first: $ME update"
  # The other script may be from before anybody asked, and only this one is in the folder where the owner types.
  case "$command" in start | update | back) note_typed || true ;; esac
  exec 9>&-
  exec "$BASH" "$script" "$command" ${typed[@]+"${typed[@]}"}
}

# --- One at a time ----------------------------------------------------------------------------------

# The lock holds who has it: the command, its process, and `app` when the app asked for it. It is let go when the last process that has it
# open ends, so nothing that outlives the command may have it: see `apart`.
holds_lock() { [[ "$1" =~ ^[0-9]+$ ]] && [ "/proc/$1/fd/9" -ef "$folder/lock" ]; }

for_app=

# What to do when the lock is not to be had: $1 has it, and $2 says if the app asked for that.
busy() {
  [ "$1$2" != updateapp ] ||
    fail "An update that was asked for in the app is at work. Nothing was done. See: $ME status. To end it: $ME stop"
  fail "Another command is at work in this test: \`$1\`. Nothing was done. See: $ME status. To end it: $ME stop"
}

# Waits $1 seconds at most for the lock. When the command that took it was killed, something it had begun has
# the lock now, and goes on to its end. But nobody waits for a fetch, which can wait long for a
# server. And who types `stop` waits for nothing: a version that is being started stops what it started.
wait_for_lock() {
  local until=$((SECONDS + $1))
  until flock -w 1 9; do
    [ "$SECONDS" -lt "$until" ] || return 1
    # Asked each time: another command can have had its turn meanwhile.
    somebody_works || case "$command" in
      stop | clean) end_softly "$FETCH" "$BUILD" ;;
      *) end_softly "$FETCH" ;;
    esac
  done
}

take_lock() {
  local what='' who='' whose='' patience now
  while :; do
    need_folder
    exec 9>>"$folder/lock"
    if ! flock -n 9; then
      read -r what who whose <"$folder/lock" || true
      case "$command" in
        stop | clean)
          # A `start` ends when it is told to, and so do an update that only prepares and a `back` that asks.
          # What changes the version goes on to its end, some minutes at most.
          say "Waiting for \`${what:-another command}\` to end..."
          case "$what" in start | update | look | back) ! holds_lock "$who" || kill -TERM "$who" 2>/dev/null || true ;; esac
          wait_for_lock 1800 || fail "\`$what\` did not end in half an hour. Nothing was done. See: $ME status"
          ;;
        *)
          # Nobody waits for a look: it changes nothing, and the network can make it long.
          [ "$what" != look ] || ! holds_lock "$who" || kill -TERM "$who" 2>/dev/null || true
          # What a killed command had begun ends by itself, and so does the updater when it puts things right.
          # A look was just told to end. On a slow computer that takes longer than the five seconds.
          if [ "$what" = look ]; then patience=60; elif holds_lock "$who" && [ "$what $whose" != "start app" ]; then patience=5; else patience=300; fi
          # A `start` waits for another one: the computer can type one while the owner types theirs.
          [ "$command $what" != "start start" ] || patience=300
          wait_for_lock "$patience" || busy "${what:-unknown}" "$whose"
          ;;
      esac
    fi
    # `clean` may have deleted the folder meanwhile, and the lock with it.
    ! [ "$folder/lock" -ef "/proc/$BASHPID/fd/9" ] || break
    exec 9>&-
  done
  say "$command $BASHPID $for_app" >"$folder/lock"
  # Whoever has the lock knows that no update is at work. So what still builds is of one that was killed.
  end_all "$BUILD"
  # These two act on all that has the test's mark, whatever version it is of, and even on a disk that is full.
  # And to turn off the start with the computer needs no version.
  case "$command $asked" in "stop " | "clean " | "autostart off") return 0 ;; esac
  now="$(current)" || exit 1
  ! is_lost "$now" || { say_lost "$now" && set_current "$now"; } || exit 1
}

# Whether the command that wrote that it has the lock still does. If not, what it began may.
somebody_works() {
  local who=''
  read -r _ who _ <"$folder/lock" || true
  holds_lock "$who"
}

# Whether somebody has the lock.
locked() { [ -e "$folder/lock" ] && ! (flock -n 8) 8<"$folder/lock"; }

# For a command that acts on the version that runs, and by itself. That can change while it waits.
in_turn() {
  hand_over
  need_folder
  take_lock
  hand_over
}

# The first folder above the test folder that someone else could change, and why.
open_ancestor() {
  local at="$folder" mode owner
  while [ "$at" != / ]; do
    at="$(dirname -- "$at")"
    [ -e "$at" ] || continue
    read -r mode owner < <(stat -c '%a %u' -- "$at")
    if [ "$owner" != 0 ] && [ "$owner" != "$(id -u)" ]; then
      say "$at belongs to another user"
      return
    fi
    if [ $((8#$mode & 8#022)) -ne 0 ] && [ $((8#$mode & 8#1000)) -eq 0 ]; then
      say "$at can be changed by other users of this computer (chmod go-w \"$at\" closes it)"
      return
    fi
  done
}

# --- Processes --------------------------------------------------------------------------------------

# Whether process $1 is one this script started, by its environment and not by its number alone. The
# environment is empty for an instant when a process becomes another program, so a "no" about one that
# starts right now is not yet an end: `ended` tells that.
is_marked() { grep -qzxF -e "$MARK" -e "$UPDATER" "/proc/$1/environ" 2>/dev/null; }

# Every process that has one of these lines in its environment, and the end of them all.
carrying() { { grep -lazxF "${@/#/--regexp=}" /proc/[0-9]*/environ 2>/dev/null || true; } | cut -d/ -f3; }
none_carries() { [ -z "$(carrying "$1")" ]; }
# shellcheck disable=SC2046 # PIDs, one per word.
end_softly() { kill -TERM $(carrying "$@") 2>/dev/null || true; }
end_all() {
  local seen=''
  # With its number: called by a trap, bash 5.2 takes a bare one for the code from before the signal, and the
  # script would end there with no word. The same holds for what else a trap calls.
  ! all_over carrying "$1" || return 0
  end_softly "$1"
  # shellcheck disable=SC2046
  within 5 all_over carrying "$1" || kill -KILL $(carrying "$1") 2>/dev/null || true
  within 5 all_over carrying "$1" || true
}

piece_pid() {
  local pid
  pid="$(cat "$folder/pids/$1" 2>/dev/null)" || return 1
  [ -n "$pid" ] && is_marked "$pid" && say "$pid"
}

# Every process of the test: what this script started, the launcher's part of a bot's session, and the
# bot's provider with all it runs.
marked() {
  { grep -lazx -e "$(as_words "$MARK")" -e "FOLDBOTS_LAUNCH_LABEL=$(as_words "$folder")" -e "$bot_homes" \
    /proc/[0-9]*/environ 2>/dev/null || true; } | cut -d/ -f3
}
# Text $1 as a pattern that is that text and no other.
# shellcheck disable=SC2001 # A replacement of bash's own cannot repeat what it found in every version.
as_words() { sed 's/[][\.*^$]/\\&/g' <<<"$1"; }
# The home of a bot's provider: of the bot of this test, and of each one made in the app.
bot_homes="HOME=$(as_words "$folder")/\\(bots/$BOT\\|app/bots/[^/]*/g[0-9]*\\)/state"

# Every mount in the folder, in any view of the disk that a process of this user has. Each is as the
# kernel writes it, a space as \040 and a backslash as \134: `plain` gives the path itself.
mounts() {
  local at="${folder//\\/\\134}/"
  at="${at// /\\040}"
  { grep -haF -- " $at" /proc/[0-9]*/mountinfo 2>/dev/null || true; } |
    at="$at" awk 'index($5, ENVIRON["at"]) == 1 { print $5 }' | sort -ru
}
no_mounts() { [ -z "$(mounts)" ]; }
plain() { printf '%b' "$1"; }

# Runs a command with nothing of the caller's environment. It leads a session of its own, so it stays
# when the terminal or the SSH connection that started it ends. $mark is its mark, if it is not MARK.
apart() { exec setsid env -i "${mark:-$MARK}" PATH=/usr/bin:/bin LANG=C.UTF-8 "$@" 9>&-; }

# Waits $1 seconds at most, until the rest is true.
within() {
  local until=$((SECONDS + $1))
  shift
  until "$@"; do
    [ "$SECONDS" -lt "$until" ] || return 1
    sleep 0.1
  done
}

# Whether process $1 ends at this moment. It loses its environment first, and has its ports and its files until
# the last of its threads is over: on a busy computer that was seen to take a quarter of a second.
ending() {
  local state
  [ -O "/proc/$1" ] && ! grep -qz '' "/proc/$1/environ" 2>/dev/null || return 1
  # Its state and its threads. What is dead and waits for its parent has nothing any more.
  state="$(sed -nE 's/^(State|Threads):[[:space:]]*([^[:space:]]+).*/\2/p' "/proc/$1/status" 2>/dev/null | tr '\n' ' ')" || true
  case "$state" in "" | [ZX]" 0 " | [ZX]" 1 ") return 1 ;; esac
}

gone() { ! is_marked "$1" && ! ending "$1"; }

# The processes that were written down in pids/$1, one in a line, but for a number that is another program's by
# now: one with no mark, that began after it was written. `ps` counts whole seconds, so two more are given.
noted() {
  local pid age written
  written="$(stat -c %Y -- "$folder/pids/$1" 2>/dev/null)" || return 0
  while read -r pid; do
    age="$(ps -o etimes= -p "$pid" 2>/dev/null)" || continue
    if is_marked "$pid" || [ $(($(date +%s) - age)) -le $((written + 2)) ]; then say "$pid"; fi
  done <"$folder/pids/$1"
}
none_marked() { [ -z "$(marked)" ]; }

stop_piece() {
  local pid
  pid="$(noted "$1")"
  if [ -n "$pid" ]; then
    ! is_marked "$pid" || kill -TERM "$pid" 2>/dev/null || true
    within 15 gone "$pid" || ! is_marked "$pid" || kill -KILL "$pid" 2>/dev/null || true
    within 5 gone "$pid" || true
  fi
  rm -f -- "$folder/pids/$1"
}

# Whether the command given names no process, and none that it named before still ends. Those are in $seen,
# which is the caller's.
all_over() {
  local pid now
  now="$("$@")"
  seen+=" $now"
  [ -z "$now" ] || return 1
  for pid in $seen; do ! ending "$pid" || return 1; done
}

# Stops everything, looks, and says what is left. It fails if anything is.
stop_all() {
  local piece pid mount left=0 seen still=''
  # What the last `stop` saw does not carry the mark any more.
  seen="$(marked) $(noted ending)"
  for piece in server engine node; do stop_piece "$piece"; done
  # A bot's session ends with T3 Code, a moment later.
  if ! within 10 all_over marked; then
    # shellcheck disable=SC2046 # PIDs, one per word.
    kill -TERM $(marked) 2>/dev/null || true
    # shellcheck disable=SC2046
    within 10 all_over marked || kill -KILL $(marked) 2>/dev/null || true
    within 5 all_over marked || true
  fi
  while IFS= read -r mount; do
    fusermount3 -uz -- "$(plain "$mount")" </dev/null 2>/dev/null || true
  done < <(mounts)
  # A program that has just made a view of the disk for itself has a copy of each, and is over in a moment.
  within 10 no_mounts || true
  for pid in $(marked); do
    say "Still running: process $pid ($(tr '\0\n' '  ' 2>/dev/null <"/proc/$pid/comm" | shown || true))"
    left=1
  done
  for pid in $(tr -s ' ' '\n' <<<"$seen" | sort -u); do
    ! ending "$pid" || { say "Still ending: process $pid"; still+="$pid"$'\n' left=1; }
  done
  rm -f -- "$folder/pids/ending"
  [ -z "$still" ] || { printf '%s' "$still" >"$folder/pids/ending"; } 2>/dev/null || true
  while IFS= read -r mount; do
    say "Still mounted: $(plain "$mount" | shown)"
    left=1
  done < <(mounts)
  return "$left"
}

# For a `start` that does not go on: ends what it began, before a word of it. The connection may be gone,
# and then every word fails and whoever speaks first never acts. What is to say of it is in $outcome.
outcome=
bring_down() {
  local pid
  trap '' INT TERM HUP PIPE
  trap - EXIT
  # What it began a moment ago does not carry the mark yet, and it is this script's own child.
  for pid in $(jobs -pr); do is_marked "$pid" || kill -KILL "$pid" 2>/dev/null || true; done
  # That of another version's script is ended by whoever began the update.
  [ "$command" != start ] || stop_piece updater
  if outcome="$(stop_all)"; then
    outcome="What had started is stopped."
  else
    outcome+=$'\n'"The lines above are what is left. Stop it with: $ME stop"
  fi
  # One that was becoming another program at each look.
  for pid in $(jobs -pr); do kill -KILL "$pid" 2>/dev/null || true; done
}

# --- Words -----------------------------------------------------------------------------------------

# T3 Code's own words, without what is secret in them. When it starts it prints a pairing token, twice
# in links, and once more as a picture made of blocks (U+2580 to U+259F) that a camera reads. Of a line
# that speaks of a token, of pairing or of a secret only CUT is left, and the picture and empty lines are
# left out. The rest is kept: what it says when it fails is there.
CUT="(cut)"
engine_words() {
  apart LC_ALL=C sed -uE -e 's/\x1b\[[0-9;?]*[A-Za-z]//g; s/[\x00-\x08\x0b-\x1f\x7f]//g' \
    -e "/\\xe2\\x96[\\x80-\\x9f]/d; /^\\s*\$/d; s/.*(token|pair|secret).*/$CUT/I"
}

# The last lines of a log. None should hold a secret. What looks like one is cut all the same.
last_lines() {
  local log="$folder/logs/$1.log" cut
  [ -s "$log" ] || { say "    (its log is empty)"; return 0; }
  cut="$(grep -acxF -- "$CUT" "$log" || true)"
  { grep -avxF -- "$CUT" "$log" || true; } | tail -n "$2" | shown |
    sed -E 's/sk-ant-[A-Za-z0-9_-]+/(cut)/g; s/(#|token=|Bearer )[A-Za-z0-9._-]{16,}/\1(cut)/g; s/^/    /'
  [ "$cut" = 0 ] || say "    Lines cut, since they could hold a secret: $cut"
}

json() {
  local text="$1"
  text="${text//\\/\\\\}"
  printf '"%s"' "${text//\"/\\\"}"
}

# --- setup -----------------------------------------------------------------------------------------

missing=()
lacks() { missing+=("- $1"$'\n'"  $2"); }
# Whether one of them is for the wall alone.
wall_lacks=
lacks_for_wall() { wall_lacks=yes; lacks "$@"; }

# What the computer needs, as the suites of the launcher and the node check it.
check_computer() {
  local tool
  [ "$(uname -s)-$(uname -m)" = Linux-x86_64 ] ||
    fail "This test runs on Linux on a 64-bit Intel or AMD computer only, and this is $(uname -s) on $(uname -m)."
  for tool in git curl flock setsid tar sha256sum $(no_wall || echo unshare); do
    command -v "$tool" >/dev/null ||
      lacks "$tool is missing." "Arch: sudo pacman -S git curl util-linux tar coreutils. Debian or Ubuntu: sudo apt-get install git curl util-linux tar coreutils"
  done
  [ -x /usr/bin/git ] || lacks "git is not at /usr/bin/git." "Install the system's own git."
  [ -n "$built" ] || command -v mise >/dev/null ||
    lacks "mise is not on PATH. It brings Rust, Node and Flutter in the versions this repository names." "See https://mise.jdx.dev, and open a new terminal after you install it."
  if no_wall; then check_environment; else check_for_wall; fi
  [ "${#missing[@]}" -eq 0 ] || {
    say "This computer is not ready. What is missing, and what to do:" >&2
    printf '%s\n' "${missing[@]}" >&2
    [ -z "$wall_lacks" ] ||
      say "Or have no wall around the bots, on this computer alone. They can then do all that your user can. Read docs/first-bot.md about it first: $ME setup --no-wall" >&2
    exit 1
  }
}

# What the wall around each bot needs.
check_for_wall() {
  local helper version major minor words
  [ -x /usr/bin/bwrap ] ||
    lacks_for_wall "bubblewrap is missing: it is the wall around the bot." "Arch: sudo pacman -S bubblewrap. Debian or Ubuntu: sudo apt-get install bubblewrap"
  if ! [ -c /dev/fuse ] || ! [ -r /dev/fuse ] || ! [ -w /dev/fuse ]; then
    lacks_for_wall "/dev/fuse is not there, or this user cannot use it." "sudo modprobe fuse"
  fi
  # The launcher looks for it here, whatever PATH is.
  if helper="$(PATH=/usr/local/bin:/usr/bin:/bin command -v fusermount3)"; then
    [ -u "$helper" ] || lacks_for_wall "$helper may not mount for this user." "sudo chmod u+s $helper"
    version="$("$helper" -V | sed -n 's/.*version: *\([0-9]*\)\.\([0-9]*\).*/\1 \2/p')"
    read -r major minor <<<"${version:-0 0}"
    [ "$major" -gt 3 ] || { [ "$major" -eq 3 ] && [ "$minor" -ge 15 ]; } ||
      lacks_for_wall "fusermount3 is version $major.$minor, and the bot needs 3.15 or newer." "Update fuse3, or install libfuse 3.15 or newer."
  else
    lacks_for_wall "fusermount3 is missing." "Arch: sudo pacman -S fuse3. Debian or Ubuntu: sudo apt-get install fuse3"
  fi
  if ! unshare -Urm true 2>/dev/null; then
    lacks_for_wall "This user may not make user namespaces, and the wall around the bot needs them." "On Ubuntu: sudo sysctl kernel.apparmor_restrict_unprivileged_userns=0"
  elif [ -x /usr/bin/bwrap ] && ! words="$("${FOLDBOTS_TEST_BWRAP:-/usr/bin/bwrap}" "${NAMESPACE[@]}" unshare -m true 2>&1 </dev/null)"; then
    lacks_for_wall "The wall around the bot cannot start: this computer lets bubblewrap make a namespace, and mount nothing in it. It says: $(shown <<<"$words" | head -n 3 | paste -sd' ')" \
      "On Ubuntu that is AppArmor, by its profile for bwrap (bwrap-userns-restrict). This script changes nothing of it."
  fi
}

# How the launcher starts bubblewrap for a bot, word by word: NAMESPACE in crates/launch/src/run.rs. In it the
# launcher mounts, which `unshare -m` does too.
NAMESPACE=(--unshare-user --unshare-pid --die-with-parent --cap-add CAP_SYS_ADMIN --dev-bind / / --proc /proc)

check_ports() {
  local port
  for port in "$page_port" "$engine_port"; do
    [[ "$port" =~ ^[1-9][0-9]{3,4}$ ]] && [ "$port" -ge 1024 ] && [ "$port" -le 65535 ] ||
      fail "\"$port\" is not a port this test can use. Name one from 1024 to 65535."
    [ "$port" != 3773 ] || fail "Port 3773 is your own T3 Code's, and this test never uses it. Name another."
  done
  [ "$page_port" != "$engine_port" ] || fail "The page and T3 Code need a port each, and both are $page_port."
  # One that answers is in use. Nothing is sent to it.
  if (exec 3<>"/dev/tcp/127.0.0.1/$page_port") 2>/dev/null; then
    fail "Port $page_port, for the page, is in use by another program. Nothing was started. Stop that program, or name another port and set up again: FOLDBOTS_TEST_PAGE_PORT=5181 $ME setup"
  fi
  if (exec 3<>"/dev/tcp/127.0.0.1/$engine_port") 2>/dev/null; then
    fail "Port $engine_port, for the test's T3 Code, is in use by another program. Nothing was started. Stop that program, or name another port and set up again: FOLDBOTS_TEST_ENGINE_PORT=4774 $ME setup"
  fi
}

is_program() {
  local magic=
  IFS= LC_ALL=C read -r -N 4 magic <"$1" 2>/dev/null || true
  [ "$magic" = $'\x7fELF' ]
}

# Where `claude` leads: through links, and through a shell script whose last act is to start another
# program by its whole path. A script that names none is passed over for the next `claude` on PATH.
find_claude() {
  local at real
  while IFS= read -r at; do
    real="$(readlink -f -- "$at")" || continue
    for _ in 1 2 3; do
      is_program "$real" && { say "$real"; return; }
      real="$(sed -nE 's/^[[:space:]]*exec[[:space:]]+"?(\/[^"[:space:]]+).*/\1/p' "$real" 2>/dev/null | tail -n 1)"
      [ -n "$real" ] || break
      real="$(readlink -f -- "$real")" || break
    done
  done < <(type -aP claude)
  return 1
}

check_login() {
  local file="$login/.credentials.json" kind mode owner
  if ! [ -e "$file" ] && ! [ -L "$file" ]; then
    fail "There is no Claude Code login in $login. Open Claude Code and sign in, then run setup again. If your login is in another folder: $ME setup --login FOLDER"
  fi
  # With no wall there is no launcher that reads it: Claude Code does, as in a terminal.
  ! no_wall || return 0
  # Its kind, mode and owner. This script never opens it.
  IFS='|' read -r kind mode owner < <(stat -c '%F|%a|%u' -- "$file")
  [[ "$kind" = regular* ]] || fail "$file is a $kind, and the bot's launcher takes only a plain file."
  [ "$owner" = "$(id -u)" ] || fail "$file belongs to another user."
  [ "$mode" = 600 ] || fail "$file can be read by others (its mode is $mode). Close it, and run setup again: chmod 600 \"$file\""
}

# $1 is what to ask, $2 the default. With no terminal, or with --yes, the default is the answer.
ask() {
  local answer=
  if [ -z "$yes" ] && [ -t 0 ]; then
    read -r -p "$1 [$2]: " answer || true
  fi
  say "${answer:-$2}"
}

SAMPLE="a small sample project"

# The folders where neither the project nor the test folder may be: what they are, and where.
private_folders() {
  local name
  say "Claude Code's own folder|$home/.claude"
  say "the folder of the login|$login"
  for name in .ssh .gnupg .config .t3; do say "your ~/$name|$home/$name"; done
}

# Which of the lines on standard input, as `private_folders` writes them, names folder $1 or one above it.
inside_one() {
  local rule kept
  while IFS= read -r rule; do
    kept="$(realpath -m -- "${rule#*|}")"
    case "$1/" in "$kept/"*) say "it is in ${rule%%|*} ($kept)"; return ;; esac
  done
}

not_for_a_bot() { fail "$project cannot be the project: $1. A copy of it would hand the bot what is private. Name the folder of one project."; }

# The git repository that folder $1 is in, itself or a folder above it.
repository_of() {
  local at="$1"
  while ! [ -e "$at/.git" ]; do
    [ "$at" != / ] || return 1
    at="$(dirname -- "$at")"
  done
  say "$at"
}

# git's own folder of a repository, bare or not, that folder $1 is or is in.
gits_own_folder() {
  local at="$1"
  while ! { [ -e "$at/HEAD" ] && [ -d "$at/objects" ] && [ -d "$at/refs" ]; }; do
    [ "$at" != / ] || return 1
    at="$(dirname -- "$at")"
  done
  say "$at"
}

# The first repository in folder $1, at any depth: a `.git`, or a folder that is git's own by another name.
repository_below() {
  # shellcheck disable=SC2016 # It is the other shell's.
  find "$1" \( -name .git -o -name objects -type d -exec sh -c '[ -e "$1/../HEAD" ] && [ -d "$1/../refs" ]' _ {} \; \) -printf '%h\n' -quit 2>/dev/null || true
}
refuse_the_one_below() { fail "$project is in no git repository, and has one in it: ${1/#"$2"/"$project"}. A copy of the whole would hand the bot that one's history, and what git ignores there. Name that folder itself, or one with no repository in it."; }

# The path of folder $1 in its repository $2. Nothing, for the repository's own folder.
path_in() {
  local inside="${1#"${2%/}"}"
  say "${inside#/}"
}

check_project() {
  local kept why at
  [ "$project" != "$SAMPLE" ] || return 0
  # The copy that is there stays, whatever became of the original.
  [ ! -d "$folder/bots/$BOT/project" ] || return 0
  # What is typed at the question reaches no shell, which would have made a home of the tilde.
  # shellcheck disable=SC2088
  case "$project" in "~" | "~/"*) project="$home${project#\~}" ;; esac
  [ -d "$project" ] || fail "There is no folder at $project. Name one that is there, or none for a sample project."
  project="$(realpath -- "$project")"
  why="$(inside_one "$project" < <(private_folders && say "the test folder|$folder"))"
  [ -z "$why" ] || not_for_a_bot "$why"
  for kept in "$home" "$login" "$folder"; do
    kept="$(realpath -m -- "$kept")"
    case "$kept/" in "${project%/}/"*) not_for_a_bot "it is $kept, or holds it" ;; esac
  done
  # Another account's login, wherever it is.
  at="$project"
  while :; do
    if [ -e "$at/.credentials.json" ] || [ -L "$at/.credentials.json" ]; then
      not_for_a_bot "a Claude Code login is in it, or in a folder above it ($at/.credentials.json)"
    fi
    [ "$at" != / ] || break
    at="$(dirname -- "$at")"
  done
  at="$(find "$project" -name .credentials.json -print -quit 2>/dev/null || true)"
  [ -z "$at" ] || not_for_a_bot "a Claude Code login is in it ($at)"
  if at="$(gits_own_folder "$project")"; then
    not_for_a_bot "it is git's own folder of a repository ($at), with the whole history, and not the files of a project"
  fi
  # Said now, and not after the build. git's own words, if it has any, come before these.
  if at="$(repository_of "$project")"; then
    # Its files, without the submodules (160000): of those a repository has only the name.
    [ -n "$(read_git "$at" ls-tree -r "HEAD:$(path_in "$project" "$at")" | grep -av '^160000 ' | head -n 1)" ] ||
      fail "Nothing in $project is in the last commit of the git repository at $at, and this script copies only what is. What git does not have can be private, such as a .env file. Commit what the bot may have, or name another folder."
  else
    at="$(repository_below "$project")"
    [ -z "$at" ] || refuse_the_one_below "$at" "$project"
  fi
}

# git with no settings of anybody's, and with no maintenance that goes on after it ends. By itself it
# looks for a repository in the folders above too, and there may be one of the owner's. So what reads a
# repository goes by `read_git`, and what writes in one by `write_git`.
plain_git() {
  env -i PATH=/usr/bin:/bin HOME=/nonexistent GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 GIT_TERMINAL_PROMPT=0 \
    GIT_OPTIONAL_LOCKS=0 "${git_has[@]}" \
    /usr/bin/git -c maintenance.auto=false -c gc.auto=0 -c user.name="First bot test" -c user.email=first-bot@example.invalid -c init.defaultBranch=main "$@"
}
git_has=()

# git in the repository of folder $1, or in none. git still finds it by itself, since only then does it look
# whose it is, and a checkout can be a worktree, whose .git is a file.
read_git() {
  local git_has=(GIT_CEILING_DIRECTORIES="$(dirname -- "$1")")
  plain_git -C "$1" "${@:2}"
}

# git in the repository that this script made in folder $1, which is named to it: it looks nowhere.
write_git() { plain_git -C "$1" --git-dir="$1/.git" --work-tree="$1" "${@:2}"; }

# Makes folder $1 a repository with one commit. The rest goes to `git add`.
commit_all() {
  plain_git init -q -- "$1"
  write_git "$1" add -A "${@:2}"
  write_git "$1" commit -q --allow-empty -m "The project as the bot got it"
}

make_project() {
  local at="$folder/bots/$BOT/project" new="$folder/bots/$BOT/project.new" whole="$folder/bots/$BOT/project.whole" top inside below
  if [ -d "$at" ]; then
    say "Kept the bot's project with all it did there: $at"
    return
  fi
  rm -rf -- "$new" "$whole"
  if [ "$project" = "$SAMPLE" ]; then
    mkdir "$new"
    printf '# Corner bakery\n\nA made-up project for a first test: the price list of a bakery, and a script that adds up an order.\n' >"$new/README.md"
    printf 'item,price\nbread,4.50\ncake,12.00\ncoffee,3.25\n' >"$new/prices.csv"
    # shellcheck disable=SC2016 # It is the sample's own text.
    printf '#!/bin/sh\n# Adds up an order: ./order.sh bread coffee\ntotal=0\nfor item; do\n  price=$(sed -n "s/^$item,//p" prices.csv)\n  total=$(echo "$total $price" | awk "{ print \\$1 + \\$2 }")\ndone\necho "Total: $total"\n' >"$new/order.sh"
    chmod 755 "$new/order.sh"
    commit_all "$new"
  elif top="$(repository_of "$project")"; then
    inside="$(path_in "$project" "$top")"
    # A repository keeps what was taken out of it: deleted files, stashes, commits that were amended,
    # other branches. So the bot gets the files of the last commit, in a repository that begins there.
    if ! plain_git clone -q --no-local --depth 1 --no-tags --no-checkout -- "$top" "$whole" ||
      ! write_git "$whole" checkout -q HEAD -- ":(top,literal)$inside"; then
      fail "git could not copy $project. Its own words are above."
    fi
    rm -rf -- "$whole/.git"
    mv -T -- "$whole${inside:+/$inside}" "$new"
    rm -rf -- "$whole"
    # What is committed goes in, also where a .gitignore names it.
    commit_all "$new" -f
    say "Copied the files of the last commit in $project. Not copied: what is not committed, such as a .env that git ignores, and the history, with its deleted files, other branches and stashes."
  else
    cp -a -- "$project" "$new"
    # Once more, in the copy itself: the build took minutes.
    below="$(repository_below "$new")"
    if [ -n "$below" ]; then
      rm -rf -- "$new"
      refuse_the_one_below "$below" "$new"
    fi
    commit_all "$new"
    say "Copied all of $project, because it is in no git repository, and none is in it: hidden files too, such as a .env, and what a .gitignore names. The bot can read all of it."
  fi
  # A project that is there is never made again, so it is whole on the disk before it has its name.
  flush "$new"
  mv -T -- "$new" "$at"
  to_disk "$folder/bots/$BOT"
}

# Copies file $1 to $2 under one name of its own: the launcher takes no program with a second one.
place() {
  cp --reflink=auto -- "$1" "$2.new"
  chmod 700 "$2.new"
  to_disk "$2.new"
  mv -fT -- "$2.new" "$2"
}

# Copies the Claude Code program $1, after the copy itself said that it is one: a shortcut can lead to
# another program, such as `env` or `node`. It is asked with an empty home and no network, but for a computer
# that has no wall and cannot take the network away.
place_claude() {
  local copy="$folder/claude/claude" empty="$folder/engine-tmp/empty" version offline=(unshare -Urn)
  ! no_wall || unshare -Urn true 2>/dev/null || offline=()
  say "Copying the Claude Code program: $1"
  [ "$(readlink -f -- "$(type -P claude || true)")" = "$1" ] ||
    say "  The \`claude\` you type is a shortcut that starts it. If the shortcut switches between accounts, check that the login below is the right one."
  place "$1" "$copy.asked"
  mkdir -p "$empty"
  version="$(env -i PATH=/usr/bin:/bin HOME="$empty" CLAUDE_CONFIG_DIR="$empty" \
    timeout 60 "${offline[@]}" "$copy.asked" --version </dev/null 2>/dev/null | shown)" || true
  version="${version%%$'\n'*}"
  rm -rf -- "$empty"
  if [[ "$version" != *"(Claude Code)"* ]]; then
    rm -f -- "$copy.asked"
    fail "$1 is not Claude Code. Asked for its version, it said: ${version:-nothing}. The setup stopped here. Name the program's own file: $ME setup --claude FILE. On Arch Linux that is /usr/lib/claude-code/claude"
  fi
  mv -fT -- "$copy.asked" "$copy"
  say "  Its version: $version"
}

place_folder() {
  rm -rf -- "$2.new"
  cp -a --reflink=auto -- "$1" "$2.new"
  chmod -R u+rwX,go-w "$2.new"
  rm -rf -- "$2"
  mv -T -- "$2.new" "$2"
}

build() {
  local from="${CARGO_TARGET_DIR:-$root/target}/release" name engine web="$root/apps/app/build/web"
  local programs=(foldbots-node foldbots-server foldbots-launch foldbots-gitfilter jail-entry)
  if [ -n "$built" ]; then
    from="$built/bin" engine="$built/engine-program" web="$built/web"
  else
    say "Building the programs and the page. The first time takes several minutes..."
    # Cargo puts back in an instant what it has built and is still right. So what is not there after the
    # build, this build did not make: an older one would else run in its place, and nobody would know.
    rm -f -- "${programs[@]/#/$from/}"
    rm -rf -- "$web"
    (cd "$root" && mise run first-bot-build) >"$folder/logs/build.log" 2>&1 || {
      last_lines build 25 >&2
      fail "The build failed. Its last lines are above, and all of them in $folder/logs/build.log"
    }
    for name in "${programs[@]}"; do
      [ -f "$from/$name" ] || fail "The build made no $name, and this test does not run without it. Nothing was started. This is a mistake in this repository, and not in your computer: tell whoever looks after it."
    done
    [ -f "$web/index.html" ] || fail "The build made no page, and this test does not run without it. Nothing was started. This is a mistake in this repository, and not in your computer: tell whoever looks after it."
    say "Getting T3 Code 0.1.17, and checking that it is the one this repository names..."
    engine="$("$root/scripts/fetch-t3.sh")" || fail "T3 Code could not be downloaded or is not the right one. The reason is above."
    engine="$(dirname -- "$engine")"
  fi
  step built
  for name in "${programs[@]}"; do
    place "$from/$name" "$here/bin/$name"
  done
  place_folder "$web" "$here/web"
  place_folder "$engine" "$here/engine-program"
}

# T3 Code as this test runs it, for its server and for each of its commands: a home of its own, and a
# search path with these tools and no provider.
#
# It looks further than its search path (0.1.17, by runs with made-up programs; the times are from its
# text):
# - In .local/bin of its home, whatever the path is. That home is `engine-home`. The bot cannot write
#   there, nothing in this script may put a program there, and `start` refuses if one is.
# - Its server asks a login shell for the path: $SHELL, and when that one fails or takes more than 25
#   seconds, the one in /etc/passwd and /bin/bash. Those answer with the system's path, and it ran the
#   Claude Code that is on it. `start_engine` tells it to ask none.
# - Later, for a tool server's variables, it asks $SHELL alone. That one answers with this path, for
#   which it needs printenv.
wrap_engine() {
  local tool tools="$here/engine-tools"
  rm -rf -- "$tools"
  mkdir -p "$tools/bin" "$folder/engine-home" "$folder/engine-tmp"
  for tool in sh bash env git mktemp setsid fusermount3 sleep head cat rm rmdir mkdir ls uname ps pgrep kill \
    dirname basename readlink tr sed grep printenv id; do
    [ ! -e "/usr/bin/$tool" ] || ln -s "/usr/bin/$tool" "$tools/bin/$tool"
  done
  # shellcheck disable=SC2016 # It is the stand-in's own text.
  printf '#!/bin/sh\nfor command; do :; done\nexec /bin/sh -c "$command"\n' >"$tools/shell"
  {
    printf '#!/bin/bash\nexec env -i'
    printf ' %q' "$MARK" HOME="$folder/engine-home" TMPDIR="$folder/engine-tmp" PATH="$tools/bin" \
      SHELL="$tools/shell" LANG=C.UTF-8 T3CODE_HOME="$here/engine" T3CODE_NO_BROWSER=1 DO_NOT_TRACK=1 \
      GIT_CONFIG_NOSYSTEM=1 "$here/engine-program/t3"
    printf ' "$@"\n'
  } >"$here/bin/t3"
  chmod 700 "$tools/shell" "$here/bin/t3"
}

# --- Bots made in the app ---------------------------------------------------------------------------

# Every version has the same ones: what is each one's own is in `app`, and where they may not work in `never`.
# Those that this script wrote there are in `found` too. `sure` is there once it was known where every program
# of the owner's is: a terminal of theirs told, or each shell did.

# Where shell $1 of the owner's looks for programs, when it is started with $2. Its startup files run as in a
# new terminal, but with no network, nothing of this environment, and ten seconds at most. What they
# start ends with the shell. Where nobody may take a network away, which only a test with no wall gets to, they
# have it, and what they start is ended by its mark: see `note_programs`.
SHELLS="FOLDBOTS_SHELLS=$folder"
path_of() {
  local alone=(unshare -c -n -p -f --kill-child --mount-proc)
  local said
  ! no_wall || "${alone[@]}" true 2>/dev/null || alone=()
  # A file and no pipe: a pipe stays open for as long as what a startup file left behind.
  said="$(mktemp "$folder/shell.XXXXXX")" || return 0
  # shellcheck disable=SC2016 # It is the other shell's.
  (cd -- "$home" && exec timeout -s KILL 10 setsid -w "${alone[@]}" \
    env -i "$SHELLS" HOME="$home" USER="$(id -un)" LOGNAME="$(id -un)" SHELL="$1" TERM=dumb LANG=C.UTF-8 \
    PATH=/usr/local/bin:/usr/bin:/bin "$1" "$2" 'printf "\nFOLDBOTS-PATH:%s\n" "$PATH"') </dev/null >"$said" 2>/dev/null 9>&- || true
  sed -n 's/^FOLDBOTS-PATH://p' "$said" | tail -n 1
  rm -f -- "$said"
}

# The shells the owner may open: the account's, the one in use, and each with a startup file in the home.
shells() {
  local pair file
  {
    getent passwd "$(id -u)" | cut -d: -f7
    say "${SHELL-}"
    for pair in bash:.bashrc bash:.bash_profile bash:.bash_login bash:.profile \
      zsh:.zshrc zsh:.zprofile zsh:.zshenv zsh:.zlogin fish:.config/fish/config.fish; do
      file="$home/${pair#*:}"
      [ ! -e "$file" ] || type -P "${pair%%:*}" || true
    done
  } | grep '^/' | sort -u
}

# Whether the owner typed this, and neither an update nor the updater runs it: then the environment is theirs.
is_typed() { [ -z "${FOLDBOTS_UPDATE-}${FOLDBOTS_UPDATER-}" ]; }

# The folder with the scripts that the owner types. A version's own script is not there, but was started there.
checkout() {
  local at
  for at in "$root" "$PWD" "$PWD/.."; do
    at="$(realpath -m -- "$at")"
    case "$at/" in "$folder"/*) continue ;; esac
    [ -f "$at/scripts/first-bot.sh" ] || continue
    say "$at"
    return
  done
  return 1
}

# The whole path that $1 is, as the owner writes one and as bash reads one in PATH. Nothing, if it is none.
whole_path() {
  local at="$1" user
  user="$(id -un)"
  # shellcheck disable=SC2016,SC2088 # They are the owner's words, and no shell reads them here.
  case "$at/" in
    '~/'*) at="$home${at:1}" ;;
    "~$user/"*) at="$home${at:$((${#user} + 1))}" ;;
    '$HOME/'*) at="$home${at:5}" ;;
    '${HOME}/'*) at="$home${at:7}" ;;
  esac
  [[ "$at" != /* ]] || say "$at"
}

# The folders that `never` names, one in a line. With $1, the lines of the owner's that name none instead.
of_never() {
  local line at
  while IFS= read -r line; do
    line="${line#"${line%%[![:space:]]*}"}"
    line="${line%"${line##*[![:space:]]}"}"
    case "$line" in '' | '#'*) continue ;; esac
    at="$(whole_path "$line")"
    [[ "$at" != *[[:cntrl:]]* ]] || at=
    if [ -z "${1-}" ]; then
      [ -z "$at" ] || say "$at"
    # A pattern, or a remark behind the path, is a name like any other here. What this script found need not be there.
    elif [ -z "$at" ] || { [ ! -d "$at" ] && ! grep -qxF -- "$at" "$folder/found" 2>/dev/null; }; then
      say "$line"
    fi
  done < <(cat -- "$folder/never" 2>/dev/null; echo)
}

never_list() {
  local at list
  list="$(json "$folder")"
  while IFS= read -r at; do list+=", $(json "$at")"; done < <(of_never)
  say "[$list]"
}

# The folders of the owner's agents where the node does not search for where the home's hidden files lead: they
# may hold millions of files, and no program reads its settings there. They are named, and nothing in them is
# read.
not_searched_list() {
  local at list=''
  for at in "$home/.t3/artifacts" "$home/.t3/worktrees"; do
    [ ! -d "$at" ] || list+="${list:+, }$(json "$at")"
  done
  say "[$list]"
}

# Adds to `never` each folder on standard input that is in the owner's home, and says which were not there. It
# takes none away, since another terminal may not know of one, and the owner can write more.
keep_out() {
  local at has added='' never="$folder/never" real_home
  real_home="$(realpath -m -- "$home")"
  [ -e "$never" ] || write "$never" <<'END' || return 1
# No bot made in the app works in these folders, in one inside them, or in one that holds them.
# Write more below, one whole path in a line. They count from the next start on.
END
  has=$'\n'"$(<"$never")"$'\n'
  while IFS= read -r at; do
    at="$(whole_path "$at")"
    [ -n "$at" ] || continue
    at="$(realpath -ms -- "$at")"
    # Not the home itself: no bot can have that, and with it on the list none would have any folder.
    case "$at/" in "$home"/?* | "$real_home"/?*) ;; *) case "$(realpath -m -- "$at")/" in "$real_home"/?*) ;; *) continue ;; esac ;; esac
    [[ "$has$added" = *$'\n'"$at"$'\n'* ]] || added+="$at"$'\n'
  done
  [ -n "$added" ] || return 0
  # An editor may have left no end of line.
  # shellcheck disable=SC1003 # It is sed's own.
  { sed '$a\' "$never" && printf '%s' "$added"; } | write "$never" && to_disk "$folder" || return 1
  printf '%s' "$added" >>"$folder/found" || return 1
  printf '%s' "$added"
}

# Keeps what only a terminal of the owner's can tell: where it looks for programs, and where they type this.
note_typed() {
  local new
  is_typed || return 0
  new="$({ tr ':' '\n' <<<"$PATH"; checkout || true; } | keep_out)" || return 1
  ! checkout >/dev/null || : >"$folder/sure" || return 1
  [ "$command" != start ] || [ -z "$new" ] ||
    say "No bot made in the app works in these folders from now on, since you run programs from there: $(shown <<<"$new" | paste -sd, | sed 's/,/, /g'). The list is $folder/never"
}

# Adds to `never` where every shell of the owner's looks for programs: what a bot writes there runs as the
# owner. Where it cannot be known, `no-app` says so.
note_programs() {
  local told silent shell how why='' cure="To cure it: git pull, and then $ME stop, setup and start."
  told="$({
    while IFS= read -r shell; do
      for how in -ic -lic; do { path_of "$shell" "$how" | grep . || say "silent:${shell##*/}"; } & done
    done < <(shells)
    wait
  } 2>/dev/null)"
  end_all "$SHELLS"
  silent="$(sed -n 's/^silent://p' <<<"$told" | sort -u | paste -sd, | sed 's/,/, /g')"
  [ -z "$silent" ] || say "$silent" >"$here/silent" || return 1
  note_typed || return 1
  if [ ! -e "$folder/sure" ]; then
    if [ -z "$told" ] || [ -n "$silent" ]; then
      why="${silent:-No shell of yours} did not say where it looks for programs, and a bot that works there could change what you run."
    elif ! checkout >/dev/null; then
      why="It is not known in which folder you type these commands, and a bot that works there could change what you run."
    fi
    [ -z "$why" ] || { say "$why $cure" >"$here/no-app"; return; }
  fi
  { sed '/^silent:/d' <<<"$told" | tr ':' '\n'; checkout || true; } | keep_out >/dev/null || return 1
  : >"$folder/sure"
}

# Gives the version in use the list as it is now. Its own can be from before the owner closed a folder.
use_never() {
  local file="$here/node.json" line
  line="    \"never\": $(never_list),"
  { grep -q '^    "never": \[' "$file" && ! grep -qxF -- "$line" "$file"; } || return 0
  LINE="$line" awk '/^    "never": \[/ { print ENVIRON["LINE"]; next } { print }' "$file" >"$file.new" &&
    to_disk "$file.new" && mv -fT -- "$file.new" "$file"
}

# The names that a bot with no wall gets of the owner's environment, by the list of the node service: OPEN_VARIABLES
# in crates/service/src/bot.rs. It gets none that is not here.
OPEN_VARIABLES="PATH USER LOGNAME SHELL LANG LANGUAGE LC_ALL LC_COLLATE LC_CTYPE LC_MESSAGES LC_MONETARY LC_NUMERIC LC_TIME TZ
  TERM COLORTERM NO_COLOR XDG_RUNTIME_DIR XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME DBUS_SESSION_BUS_ADDRESS SSH_AUTH_SOCK"

# The value of $1 in the owner's terminal. Nothing, if it has none there.
of_owner() {
  # Bash gives itself a SHELL and a TERM where there is none, and hands neither on.
  [[ "$(declare -p "$1" 2>/dev/null)" =~ ^declare\ -[a-zA-Z]*x ]] || return 0
  if [ "$1" = LC_ALL ]; then printf %s "$owners_lc_all"; else printf %s "${!1-}"; fi
}

# What the node service would refuse, or JSON cannot hold. A bot without it would fail later, and not say why.
check_environment() {
  local one value
  for one in $OPEN_VARIABLES; do
    # The point keeps a line break at the end, which $() would drop.
    value="$(of_owner "$one"; echo .)"
    value="${value%.}"
    [ "$(LC_ALL=C && say "${#value}")" -le 4096 ] ||
      lacks "Your $one is longer than 4096 bytes, which is the most that a bot can get." "Make it shorter in this terminal, and set up again."
    { [[ "$value" != *[[:cntrl:]]* ]] && { [ -z "$value" ] || grep -qax '.*' <<<"$value"; }; } ||
      lacks "Your $one has a line break, a control character or a byte that is no text, and a bot cannot get it." "Change it in this terminal, and set up again."
  done
}

# Keeps them as they are in the terminal where `setup` is typed: an update has nothing of the owner's around it.
note_environment() {
  local one value
  for one in $OPEN_VARIABLES; do
    value="$(of_owner "$one")"
    [ -z "$value" ] || say "$one=$value"
  done | write "$folder/owner-env"
}

# The `env` of a bot with no wall, as node.json has it.
owners_env() {
  local line list=''
  while IFS= read -r line; do
    list+="${list:+, }[$(json "${line%%=*}"), $(json "${line#*=}")]"
  done <"$folder/owner-env"
  say "[$list]"
}

# What the entry of a bot with no wall says of the login: nothing, unless it is not where Claude Code looks by itself.
other_login() { [ "$login" = "$(realpath -m -- "$home/.claude")" ] || say "\"claude_config_dir\": $(json "$login"),"; }

# The `app` part of node.json. Where there can be none, `no-app` says why, and the rest runs as before there
# was one: with a part that it refuses, the node would not start at all.
app_part() {
  local at
  # The jail lets no bot write there, wherever it works.
  for at in "$home"/.local "$home"/.config "$(realpath -m -- "$home")"/.local "$(realpath -m -- "$home")"/.config; do
    case "$folder/" in "$at"/*) ;; *) continue ;; esac
    say "The test folder is in $at, where no bot can write. To have them, set up another test, with a folder in another place in FOLDBOTS_TEST." >"$here/no-app"
    return
  done
  # The longest path of a bot's socket: 107 bytes, less /app/bots/<32>/g9999/exit/egress.sock.
  if [ "$(LC_ALL=C && say "${#folder}")" -gt 42 ]; then
    say "The path $folder is too long for them: 42 characters is the most. To have them, set up another test, with a shorter path in FOLDBOTS_TEST." >"$here/no-app"
    return
  fi
  note_programs || return 1
  [ ! -s "$here/no-app" ] || return 0
  cat <<END
  "app": {
    "home": $(json "$folder/app"),
    "never": $(never_list),
    "not_searched": $(not_searched_list),
    "models": { "strongest": "claude-opus-5-6", "fastest": "claude-sonnet-5-6" },
END
  if no_wall; then
    cat <<END
    "bot": {
      "provider": "claude-code",
      $(other_login)
      "launch": {
        "home": $(json "$home"),
        "env": $(owners_env),
        "provider": $(json "$folder/claude/claude"),
        "label": $(json "$folder")
      }
    }
  },
END
    return
  fi
  cat <<END
    "bot": {
      "provider": "claude-code",
      "model_credential": "claude-login-in-jail",
      "claude_config_dir": $(json "$login"),
      "launch": {
        "home": $(json "$home"),
        "read_only": [$(json "$folder/claude")],
        "env": [["LANG", "C.UTF-8"]],
        "provider": $(json "$folder/claude/claude"),
        "label": $(json "$folder"),
        "tools": {
          "bwrap": "/usr/bin/bwrap",
          "gitfilter": $(json "$here/bin/foldbots-gitfilter"),
          "entry": $(json "$here/bin/jail-entry"),
          "git": "/usr/bin/git"
        }
      }
    }
  },
END
}

# What the owner may have to know of where the app's bots may work: why there are none, or what this cannot tell.
say_limits() {
  local lines
  if [ -s "$here/no-app" ]; then
    say "This version makes no bots in the app. $(cat -- "$here/no-app")"
    return
  fi
  [ ! -s "$here/silent" ] ||
    say "$(cat -- "$here/silent") did not say where it looks for programs, so the app may show a folder that has some. If you know of one, write it in $folder/never"
  lines="$(of_never misread | shown | head -n 10 | paste -sd';' | sed 's/;/; /g')"
  [ -z "$lines" ] || say "These lines of $folder/never name no folder that is there. Each has to be the whole path of one folder: $lines"
}

# What the owner may want to know of the app's bots, once they can be made.
say_app() {
  local open
  say_limits
  [ ! -s "$here/no-app" ] || return 0
  say "The app can make more bots. Each works in a new folder in $home/FoldBots, or in a folder of yours, on the files themselves."
  open="$(find "$home" -mindepth 1 -maxdepth 1 -type d ! -name '.*' -perm /022 -printf '%f\n' 2>/dev/null | sort | shown | head -n 10 | paste -sd, | sed 's/,/, /g')"
  [ -z "$open" ] ||
    say "It does not show these folders of $home, since others on this computer can change them: $open. To close one: chmod go-w FOLDER"
}

# --- The address that other devices call --------------------------------------------------------------

# Whether $1 is one that the page's service takes: crates/central/src/origin.rs has the rule.
is_address() {
  [[ "$1" =~ ^https://([a-z0-9_-]+\.)+([a-z0-9_-]+)(:([1-9][0-9]{0,4}))?$ ]] || return 1
  local last="${BASH_REMATCH[2]}" port="${BASH_REMATCH[4]}"
  [ "${#1}" -le 267 ] && [[ "$last" = *[!0-9]* ]] && [ "${port:-1}" -le 65535 ] && [ "$port" != 443 ]
}

# The address in file $1, a central.json. The owner may have written the line, so it can be anywhere in it.
ADDRESS='"address"[[:space:]]*:[[:space:]]*"([^"]*)"'
address_in() {
  local text
  text="$(<"$1")" || return 1
  [[ ! "$text" =~ $ADDRESS ]] || say "${BASH_REMATCH[1]}"
}

# The address in force: what the version in use has, also when the owner put it there by hand. Where there is no
# such version, the answer that was kept. A service that has another word there does not run.
outside_address() {
  local at
  if [ -n "$here" ] && [ -f "$here/central.json" ]; then at="$(address_in "$here/central.json")"; else at="$(remembered outside_address)"; fi
  ! is_address "$at" || say "$at"
}

# Gives file $1, a central.json, the address $2, or none. The rest stays, with what the owner wrote there.
put_address() {
  local file="$1" text had
  had="$(address_in "$file")" || return 1
  [ "$had" != "$2" ] || return 0
  text="$(<"$file")"
  if [[ "$text" =~ ,[[:space:]]*$ADDRESS || "$text" =~ ${ADDRESS}[[:space:]]*,[[:space:]]* ]]; then text="${text/"${BASH_REMATCH[0]}"/}"; fi
  [ -z "$2" ] || text="{"$'\n'"  \"address\": \"$2\",${text#*\{}"
  printf '%s\n' "$text" >"$file.new" && to_disk "$file.new" && mv -fT -- "$file.new" "$file"
}

keep_address() { { grep -av '^outside_address=' "$marker" && say "outside_address=$1"; } | write "$marker"; }

address() {
  local at="$asked"
  need_set_up
  if [ -z "$at" ]; then
    at="$(outside_address)"
    if [ -n "$at" ]; then
      say "Other devices call this test at $at. For a link: $ME link. To drop the address: $ME address none"
    else
      say "This test has no address for other devices. To set one: $ME address https://machine.example-tailnet.ts.net:8443"
    fi
    return
  fi
  [ "$at" != none ] || at=
  [ -z "$at" ] || is_address "$at" ||
    fail "This is not an address that other devices can call. Nothing was changed. Write https:// and the computer's whole name in small letters, with :port only when it is not 443, and nothing after, as in https://machine.example-tailnet.ts.net:8443"
  { keep_address "$at" && put_address "$here/central.json" "$at" && to_disk "$folder" "$here"; } || fail "The address could not be written. Is the disk full?"
  if [ -n "$at" ]; then say "Other devices call this test at $at, in every later version too."; else say "This test has no address for other devices any more."; fi
  if ! piece_pid server >/dev/null; then
    say "The page's service does not run now. This counts from its next start on."
    return
  fi
  restart_server
}

# Writes standard input to $1, whole or not at all, after a power cut too: the content is on the disk before it
# gets the name. Whether the name is there by then, only `to_disk` of the folder says.
write() { cat >"$1.new" && to_disk "$1.new" && mv -fT -- "$1.new" "$1"; }

# The bot of `setup`, and what stands between it and this computer: a part of node.json. $1 is its folder.
bot_part() {
  if no_wall; then
    cat <<END
  "wall": "none",
  "bots": [{
    "id": "$BOT",
    "provider": "claude-code",
    $(other_login)
    "socket_dir": $(json "$1/exit"),
    "launch": {
      "project": $(json "$1/project"),
      "private": $(json "$1/private"),
      "state": $(json "$1/state"),
      "home": $(json "$home"),
      "env": $(owners_env),
      "provider": $(json "$folder/claude/claude"),
      "label": $(json "$folder")
    }
  }],
END
    return
  fi
  # Without `credential` and `kind`, upstream has no key: the one bot pays with the login.
  cat <<END
  "upstream": { "origin": $(json "$upstream") },
  "bots": [{
    "id": "$BOT",
    "provider": "claude-code",
    "model_credential": "claude-login-in-jail",
    "claude_config_dir": $(json "$login"),
    "socket_dir": $(json "$1/exit"),
    "launch": {
      "project": $(json "$1/project"),
      "private": $(json "$1/private"),
      "state": $(json "$1/state"),
      "home": $(json "$home"),
      "read_only": [$(json "$folder/claude")],
      "env": [["HOME", $(json "$1/state")], ["LANG", "C.UTF-8"]],
      "provider": $(json "$folder/claude/claude"),
      "protect": [".claude", ".mcp.json"],
      "label": $(json "$folder"),
      "tools": {
        "bwrap": "/usr/bin/bwrap",
        "gitfilter": $(json "$here/bin/foldbots-gitfilter"),
        "entry": $(json "$here/bin/jail-entry"),
        "git": "/usr/bin/git"
      }
    }
  }],
END
}

write_files() {
  local app bot
  app="$(app_part)"
  bot="$(bot_part "$folder/bots/$BOT")"
  write "$here/node.json" <<END
{
  "format": 1,
  "run": $(json "$folder/run"),
  "launcher": $(json "$here/bin/foldbots-launch"),
  "policy": $(json "$here/policy.json"),
$bot
${app:+$app
}  "engine": {
    "endpoint": "http://127.0.0.1:$engine_port",
    "session": $(json "$folder/keys/engine-node"),
    "base_dir": $(json "$here/engine"),
    "model": $(json "$model")
  }
}
END
  # The bot reaches no other thread and starts none.
  write "$here/policy.json" <<END
{ "format": 1, "revision": 1, "bots": { "$BOT": { "launch_budget": 0, "projects": {} } } }
END
  write "$here/central.json" <<END
{
  "store": $(json "$here/central/space.db"),
  "listen": "127.0.0.1:$page_port",
  "web": $(json "$here/web"),
  "space": "My space",
  "machine": "Desktop",
  "update": { "folder": $(json "$updates") },
  "bots": [{
    "id": "$BOT",
    "name": $(json "$name"),
    "job": "Code",
    "role": "Helps with my test project",
    "look": { "shape": "cat", "color": "mint", "eyes": "round", "mouth": "smile", "cheek": "freckles", "temperament": "curious" }
  }],
  "engine": {
    "node": $(json "$here/node.json")
  }
}
END
  put_address "$here/central.json" "$called_at"
}

# Makes version $1, which comes after version $2, out of this script's own repository and by the answers in
# hand. It is whole, and on the disk, before the file that says so is.
make_version() {
  local before="$2" commit='' date='' made='' changed='' file
  version="$1" here="$(folder_of "$1")"
  rm -rf -- "${here:?}"
  mkdir -p "$here"/{bin,central,engine} "$folder/app"
  if [ -e "$root/.git" ] && commit="$(read_git "$root" rev-parse -q --verify HEAD)"; then
    date="$(read_git "$root" show -s --format=%cs HEAD)"
    made="$(stamp "$(read_git "$root" show -s --format=%ct HEAD)")"
    [ -z "$(read_git "$root" -c core.fsmonitor=false status --porcelain --untracked-files=no | head -n 1)" ] || changed=yes
  fi
  build
  wrap_engine
  write_files
  for file in first-bot.sh first-bot-update.sh first-bot-updater.sh; do place "$(dirname -- "$self")/$file" "$here/$file"; done
  flush "$here"
  write "$here/version" <<END
number=$version
before=$before
commit=$commit
date=$date
made=$made
changed=$changed
page_port=$page_port
engine_port=$engine_port
END
  to_disk "$here/version" "$here" "$folder/v"
}

# What is left when nothing goes on from the version in use.
ANEW="$ME clean, and then $ME setup. That loses every conversation of this test, and the bot's folder: copy what you want to keep."

# Refuses a setup that would put older programs over newer conversations: after an `update`, a checkout that
# nobody touched is older than what runs. Version 0 is from before this script was.
refuse_older() {
  local running mine='' what way last by_itself="let the test get the newest one by itself: $ME update"
  [ "$version" != 0 ] || return 0
  running="$(fact commit)"
  [ ! -e "$root/.git" ] || mine="$(read_git "$root" rev-parse -q --verify HEAD 2>/dev/null || true)"
  if [ -n "$running" ] && [ "$running" = "$mine" ]; then return; fi
  [ -n "$(known address)" ] ||
    by_itself="write an address that begins with https:// after \"address=\" in $updates/from, and let the test get the newest one from there: $ME update"
  last="When none of this works, the history was written again, or version $version is of a commit that was never published. For such a commit, run setup from the folder that has it. Else this is left: $ANEW"
  if [ -z "$running" ]; then
    what="This script cannot tell whether what is in $root comes after version $version, the one in use: that was set up from a folder with no git, and nobody wrote down what it is of."
    way="No setup can follow that one, but an update can. So $by_itself"
  elif [ -z "$mine" ]; then
    what="This script cannot tell whether what is in $root comes after version $version, the one in use, of $(dated "$running"): there is no git repository there that says what it is of."
    way="Run setup from a folder that git cloned, with the newest in it. Or $by_itself"
  elif ! read_git "$root" cat-file -e "$running^{commit}" 2>/dev/null; then
    what="This script cannot tell whether what is in $root (${mine:0:7}) comes after version $version, the one in use, of $(dated "$running"): the git repository there does not know that one."
    way="Get the newest there, with: git pull. Then run setup again. Or $by_itself. $last"
  elif read_git "$root" merge-base --is-ancestor "$running" "$mine"; then
    return 0
  elif read_git "$root" merge-base --is-ancestor "$mine" "$running"; then
    what="What is in $root (${mine:0:7}) is older than version $version, the one in use, of $(dated "$running")."
    way="Get the newest there, with: git pull. Then run setup again. Or $by_itself"
  else
    what="What is in $root (${mine:0:7}) and version $version, the one in use, of $(dated "$running"), do not come one after the other. Either the history was written again, or one of the two was never published."
    way="To keep every conversation, $by_itself. With commits of your own in that folder, this writes them again, after the newest ones: git pull --rebase. Then run setup again. $last"
  fi
  fail "$what A setup from there could put older programs over newer conversations, so it was refused. Nothing was changed. $way"
}

write_answers() {
  write "$marker" <<END
$ME made this folder, and its \`clean\` deletes it.
folder=$folder
project=$project
name=$name
model=$model
login=$login
page_port=$page_port
engine_port=$engine_port
outside_address=$called_at
wall=$wall
END
  to_disk "$folder"
}

# Whether this test has walls, before anything is done: what this `setup` was told, or else what an earlier one was.
# A test that has them keeps them, since each conversation goes on by what its bot kept on the other side of one.
choose_wall() {
  local answer=
  case "${FOLDBOTS_TEST_NO_WALL-}" in
    1 | yes) no_wall_asked=yes ;;
    '' | 0 | no) ;;
    *) fail "FOLDBOTS_TEST_NO_WALL is 1 for no wall around the bots, or 0. It is \"$FOLDBOTS_TEST_NO_WALL\". Nothing was done." ;;
  esac
  if no_wall; then say_wall; return; fi
  [ -n "$no_wall_asked" ] || return 0
  if is_ours && { [ -n "$before" ] || [ -n "$(left_behind)" ]; }; then
    fail "The bots of this test have a wall, and it cannot be taken away. Nothing was changed. For a test with no wall, name another folder with FOLDBOTS_TEST, or delete this one first, with its conversations: $ME clean"
  fi
  wall=none
  say_wall
  say "They can read, change and delete every file of yours, run any program, and use your logins and the network, without asking. What they break stays broken. This is for the whole test, and only you can choose it, here."
  say "Where sudo asks you no password, they are root too, and what they start with it goes on after \`stop\`."
  say "Even if you tell a bot to ask first, it does not ask for what your own Claude Code settings already allow. It can also allow itself more, in the .claude of its folder."
  [ -z "$yes" ] || return 0
  [ -t 0 ] || fail "Nothing was done. With no terminal to ask on, say it with: $ME setup --no-wall --yes"
  read -r -p "Set it up with no wall? Type yes: " answer || true
  [ "$answer" = yes ] || fail "Nothing was done."
}

setup() {
  local again='' open found why before='' next left
  if is_ours; then
    again=yes
    take_lock
    { none_marked && none_carries "$UPDATER"; } || fail "The test is running. Stop it before you set it up again: $ME stop"
  elif [ -e "$folder" ] && [ -n "$(ls -A -- "$folder" 2>&1)" ]; then
    fail "$folder is there already, and this script did not make it. Nothing in it was touched. Name another folder: FOLDBOTS_TEST=/a/whole/path $ME setup"
  fi
  open="$(open_ancestor)"
  [ -z "$open" ] || fail "$folder is not a safe place for this test: $open. Close it, or name another folder with FOLDBOTS_TEST."
  # A socket's path has 107 bytes, and this is the longest one in the folder.
  [ "${#folder}" -le 80 ] || fail "The path $folder is too long for this test, which takes 80 characters at most. Name a shorter one with FOLDBOTS_TEST."
  if [[ "$folder$home" == *[[:cntrl:]]* ]]; then fail "The test folder's path holds a character that cannot be written in a file."; fi

  # What an earlier setup was told holds until it is told otherwise.
  if [ -n "$again" ]; then
    if [ -n "$project" ] && [ -d "$folder/bots/$BOT/project" ]; then
      fail "This test already has a project, with the bot's work in it. To begin with another one, delete the test first: $ME clean"
    fi
    before="$(current)" || exit 1
    if is_whole "$before"; then
      version="$before" here="$(folder_of "$before")"
      refuse_older
    elif ! lost_its_file "$before"; then
      before=
    fi
    called_at="$(outside_address)"
    project="${project:-$(remembered project)}"
    [ -n "$name_given" ] || name="$(remembered name)" name_given=yes
    model="${model:-$(remembered model)}"
    login="${login:-$(remembered login)}"
    page_port="${page_port:-$(remembered page_port)}"
    engine_port="${engine_port:-$(remembered engine_port)}"
  fi
  choose_wall
  page_port="${page_port:-5180}"
  engine_port="${engine_port:-4773}"
  check_ports
  check_computer

  login="$(realpath -m -- "${login:-$home/.claude}")"
  why="$(inside_one "$folder" < <(private_folders))"
  [ -z "$why" ] || fail "$folder cannot be the test folder: $why. Name another with FOLDBOTS_TEST."
  check_login
  if [ -n "$program" ]; then
    found="$(readlink -f -- "$program" || true)"
    is_program "$found" ||
      fail "$program is not the Claude Code program itself. Name the program's own file with --claude."
  else
    found="$(find_claude)" ||
      fail "The Claude Code program was not found behind the \`claude\` on PATH. Install Claude Code, or name the program's own file: $ME setup --claude FILE"
  fi

  if [ -z "$project" ]; then
    project="$(ask "The project the bot works on. Name a folder and the bot gets a copy, or press Enter for" "$SAMPLE")"
  fi
  check_project
  [ -n "$name_given" ] || name="$(ask "The bot's name" Lia)"
  [[ "$name" =~ [^[:space:]] ]] && [ "${#name}" -le 40 ] && [[ "$name" != *[[:cntrl:]]* ]] ||
    fail "The bot's name must have 1 to 40 characters, on one line."
  [ -n "$model" ] || model="$(ask "The model, claude-opus-5-6 or claude-sonnet-5-6" claude-opus-5-6)"
  case "$model" in
    claude-opus-5-6 | claude-sonnet-5-6) ;;
    *) fail "This test runs claude-opus-5-6 or claude-sonnet-5-6, and not \"$model\"." ;;
  esac

  mkdir -p -- "$folder"
  chmod 700 "$folder"
  # One of an earlier test at this path, with nothing left to run: it is not the new one's.
  if unit_is_ours && [ ! -f "$folder/boot/first-bot.sh" ]; then
    remove_unit
    say "A start with the computer that was left from an earlier test here is taken away. To turn it on: $ME autostart"
  fi
  # Those of a test that is there change with its version, at the end.
  [ -n "$again" ] || { write_answers; take_lock; }
  mkdir -p "$folder"/{claude,keys,run,logs,pids,engine-home,v} \
    "$folder/bots/$BOT"/{private,state,exit}
  [ -z "$again" ] || say "Kept the answers of the last setup, but for what you named now."
  ! no_wall || note_environment || fail "$folder/owner-env could not be written. Is the disk full?"
  say "The bot is called $name and runs $model."
  place_claude "$found"
  # What a setup that did not end left.
  drop_halves
  next="$(next_version)" || exit 1
  make_version "$next" "$before"
  say "The bot will use the Claude login in $login. This script did not open it."
  make_project
  [ -z "$before" ] || copy_data "$before" "$next"
  note_source
  write_answers
  rm -f -- "$updates/trial"
  # The versions that nothing leads to any more go when this one has run for a while: the updater deletes them.
  set_current "$next"
  ! lost_its_file "${before:-none}" || say "Every conversation of the version that lost its central.json is in the new one."
  left="$(left_behind "$before")"
  [ -z "$left" ] ||
    say "What was said in $left is not in this version: a file is lost there, and without it this script cannot tell which programs can read it. It stays there: only \`clean\` deletes it."
  say ""
  say "Ready. The bot works in $folder/bots/$BOT/project, and acts there without asking."
  say_app
  say "Next: $ME start"
}

# --- start -----------------------------------------------------------------------------------------

# Stops everything, and then says that piece $1 did not start, why, and what its log says.
did_not_start() {
  local words
  words="$(last_lines "$1" 15)"
  bring_down
  {
    say "Did not start: $(title "$1"). $2"
    say "The last lines of its log ($folder/logs/$1.log):"
    say "$words"
    say "$outcome"
  } >&2 2>/dev/null || true
  exit 1
}

# `start` was interrupted, or failed where nothing else says so. $1 is how it ends.
cut_short() {
  bring_down
  say "Start did not finish. $outcome" >&2 2>/dev/null || true
  exit "$1"
}

# Starts piece $1 with its words in its log, and the last run's log beside it.
launch() {
  local piece="$1" log="$folder/logs/$1.log"
  shift
  [ ! -e "$log" ] || mv -fT -- "$log" "$log.before"
  # Whoever waits for its words finds the log, also before there are any.
  : >"$log"
  (apart "$@") </dev/null >"$log" 2>&1 &
  echo "$!" >"$folder/pids/$piece"
}

# Whether piece $1, which this very command started, is no more.
ended() { ! kill -0 "$(cat "$folder/pids/$1")" 2>/dev/null; }

# Whether the log of piece $1 has the line $2, or the piece ended: `began` tells the two apart.
told_or_ended() { grep -qE -- "$2" "$folder/logs/$1.log" || ended "$1"; }

# Waits for the line $2 in the log of piece $1.
began() {
  within 60 told_or_ended "$1" "$2" || did_not_start "$1" "It said nothing for a minute."
  grep -qE -- "$2" "$folder/logs/$1.log" || did_not_start "$1" "It ended by itself."
}

# Ends the start if one of these pieces, that were all ready, is no more.
still_up() {
  local piece
  for piece in "$@"; do
    ! ended "$piece" || did_not_start "$piece" "It ended right after it was ready."
  done
}

start_engine() {
  local words="$folder/pids/engine.words" log="$folder/logs/engine.log" seen="$here/engine/caches" told
  # What a desktop app tells it when it starts it. `shellEnvironmentPrepared` is what matters here: it
  # asks no login shell for a search path. It does not start if it cannot read this. The empty token
  # opens nothing, and the flags below say the rest.
  told='{"mode":"desktop","noBrowser":true,"port":'"$engine_port"',"host":"127.0.0.1","desktopBootstrapToken":"","shellEnvironmentPrepared":true,"tailscaleServeEnabled":false,"tailscaleServePort":443}'
  [ ! -e "$log" ] || mv -fT -- "$log" "$log.before"
  rm -f -- "$words" "$seen/claudeAgent.json" "$seen/codex.json" "$updates/outside"
  mkfifo "$words"
  (engine_words) <"$words" >"$log" 2>/dev/null &
  (cd "$folder/engine-home" && exec setsid "$here/bin/t3" serve --host 127.0.0.1 --port "$engine_port" \
    --no-browser --base-dir "$here/engine" --mode web --bootstrap-fd 3) </dev/null >"$words" 2>&1 3<<<"$told" 9>&- &
  echo "$!" >"$folder/pids/engine"
  within 90 engine_answers_or_ended || did_not_start engine "It did not answer for a minute and a half."
  rm -f -- "$words"
  ! ended engine || did_not_start engine "It ended by itself."
  # It says there which providers it found by itself. It must find none.
  within 60 test -s "$seen/claudeAgent.json" -a -s "$seen/codex.json" ||
    did_not_start engine "It did not say which programs it found, so this script cannot tell that it runs none of yours."
  found_none "$seen" || {
    # So that the updater does not start it again by itself.
    { mkdir -p "$updates" && : >"$updates/outside"; } || true
    { say "$found_words" | write "$folder/logs/found.log"; } 2>/dev/null || true
    did_not_start engine "$found_words"
  }
}

# Whether T3 Code says of both providers, in folder $1, that they are not installed. Anything else is a no, and
# then $found_words is why. Its files (0.1.17) are JSON with a line for each field, two spaces in.
found_words=
found_none() {
  local driver file all='' kind='' why
  for driver in claudeAgent codex; do
    file="$1/$driver.json"
    all+=$'\n'"    $driver: $(told_of "$file")"
    ! says_not_installed "$file" || continue
    if had_no_answer "$file"; then
      kind="${kind:-unanswered}"
    elif grep -qE '"installed": *true' "$file" 2>/dev/null; then
      kind=found
    else
      [ "$kind" = found ] || kind=unclear
    fi
  done
  case "$kind" in
    '') return 0 ;;
    found) why="It found a Claude Code or a Codex $(outside), and it must find none. It has already run it, to ask what it is: this check tells you, and does not prevent it. The bot did not start. Do not use this test before you know how it found it." ;;
    unanswered) why="It looked for a Claude Code and a Codex $(outside), where it must find none, and did not get an answer in time. It says the same when there is one that hangs and when there is none and the computer is very busy, so this script cannot tell that it ran none of yours. The bot did not start." ;;
    unclear) why="It did not say clearly that it found no Claude Code and no Codex $(outside), so this script cannot tell that it runs none of yours. The bot did not start." ;;
  esac
  found_words="$why"$'\n'"What it said of each, which is also in $folder/logs/found.log:$all"
  return 1
}

says_not_installed() {
  [ "$(head -n 1 "$1" 2>/dev/null)" = "{" ] && [ "$(tail -n 1 "$1" 2>/dev/null)" = "}" ] &&
    [[ "$(grep -aE '^ {0,2}"installed"' "$1")" =~ ^'  "installed": false',?$ ]] &&
    ! grep -qaE '"installed": *true|status has not been checked' "$1"
}

# It writes `"installed": true` also when the time it gives a program to answer, 20 seconds, is over: in the
# program of 0.1.17, checkClaudeProviderStatus (line 575190) and checkCodexProviderStatus (line 583642).
had_no_answer() {
  [ "$(field "$1" installed)$(field "$1" version)" = truenull ] &&
    [[ "$(field "$1" message)" =~ ^\"('Claude Agent CLI is installed but failed to run. Timed out while running command.'|'Timed out while checking Codex app-server provider status.')\"$ ]]
}

# Field $2 of file $1, as it is there.
field() { LC_ALL=C sed -nE "s/^  \"$2\": (.*[^,]),?\$/\1/p" "$1" 2>/dev/null | head -n 1; }

# What may be shown of file $1. The rest of it can name an account, and so can a message, which may quote a
# program: of one, only what T3 Code itself always says is left.
told_of() {
  local message known installed status version at
  [ -r "$1" ] || { printf '(its file cannot be read)'; return 0; }
  installed="$(only "$(field "$1" installed)" 'true|false')"
  status="$(only "$(field "$1" status)" 'ready|warning|error|disabled')"
  version="$(only "$(field "$1" version)" 'null|[0-9]+(\.[0-9]+){1,3}')"
  at="$(only "$(field "$1" checkedAt)" '[0-9]{4}-[0-9]{2}-[0-9]{2}T[0-9:.]{8,15}Z')"
  message="$(field "$1" message)"
  message="${message#\"}"
  message="${message%\"}"
  known="$(LC_ALL=C grep -aoE "^($SENTENCES)" <<<"$message" || true)"
  if [ -z "$message" ]; then
    known="(none)"
  elif [ "$known" != "$message" ]; then
    known="${known:+$known }(the rest is cut, since it could name an account)"
  fi
  printf 'installed=%s status=%s version=%s checkedAt=%s message=%s' "$installed" "$status" "$version" "$at" "$known"
}
# shellcheck disable=SC2016 # The backticks are its own.
SENTENCES='Claude Agent CLI \(`claude`\) was not found on PATH\.|Failed to execute Claude Agent CLI health check\.|Claude Agent CLI is installed but failed to run\.( Timed out while running command\.)?|Claude Agent CLI failed while checking account status\.|Could not verify Claude authentication status from initialization result\.|Timed out after [0-9.]+s while checking Claude account status\.|Claude Code is not signed in\.|(Claude|Codex) provider status has not been checked in this session yet\.|Timed out while checking Codex app-server provider status\.|Codex app-server provider probe failed:( Codex App Server process exited( with code [0-9]+)?)?|Could not start Codex CLI \(`codex`\)\.( Check Settings → Providers → Codex → Binary path on the server\. Installing ChatGPT or Codex desktop may not add codex to PATH\.)?|Codex CLI is not signed in\.'

# Value $1 without its quotes, if all of it is $2.
only() {
  local value="${1#\"}"
  value="${value%\"}"
  if [ -z "$value" ]; then printf '(none)'; elif [[ "$value" =~ ^($2)$ ]]; then printf %s "$value"; else printf '(cut)'; fi
}

engine_answers_or_ended() {
  curl -sf -m 2 -o /dev/null --noproxy '*' "http://127.0.0.1:$engine_port/.well-known/t3/environment" ||
    ended engine
}

# Writes a session of the test's T3 Code to file $1, with the rights that follow.
session() {
  local file="$folder/keys/$1" right rights=()
  shift
  for right in "$@"; do rights+=(--scope "$right"); done
  "$here/bin/t3" auth session issue --token-only --ttl 30d "${rights[@]}" --base-dir "$here/engine" \
    2>"$folder/logs/session.log" </dev/null | sed -n 1p >"$file.new" && [ -s "$file.new" ] ||
    did_not_start engine "It gave no session to the node service. Why is in $folder/logs/session.log"
  to_disk "$file.new"
  mv -fT -- "$file.new" "$file"
}

# The page's service of an older version had a session of its own, and each start made one more. This one speaks to
# T3 Code by the node service, so they are taken back here, all that this script ever made with those rights,
# in the data that this version has. The file says that it is to do, and goes once it is done.
take_back_sessions() {
  local key="$folder/keys/engine-central" all one left=0
  [ -e "$key" ] || return 0
  of_engine() { "$here/bin/t3" auth session "$@" --base-dir "$here/engine" 2>>"$folder/logs/session.log" </dev/null; }
  # One line for each: its id, its rights and whose it is. The node service's is always among them.
  all="$(of_engine list --json | tr -d '[:space:]' | sed 's/{"sessionId"/\n&/g' |
    sed -nE 's/^\{"sessionId":"([0-9a-z-]+)".*"scopes":\[([^]]*)\],"subject":"([^"]*)".*/\1 \2 \3/p')" || all=
  [ -n "$all" ] || left=1
  while read -r one; do
    [ -z "$one" ] || of_engine revoke "$one" >/dev/null || left=1
  done < <(sed -n 's/ "orchestration:read","orchestration:operate" cli-issued-session$//p' <<<"$all")
  if [ "$left" = 0 ]; then
    rm -f -- "$key"
    return
  fi
  say "An old key of the page's service could not be taken back from T3 Code. The bots work as before, and the next start tries again."
}

# The page's service lists itself below its home while it runs, and `pair` looks there. So both have one
# in the test folder: nothing is written in the owner's, and no service of theirs is found.
start_server() {
  launch server HOME="$here/central" "$here/bin/foldbots-server" --config "$here/central.json"
  began server '^listening on '
}

# Makes a new link, in $link, and in $link_outside the same one at the address that other devices call, if the
# service has one. The command that made it must go on for the link to hold, and says more later: something
# reads that and drops it, since it can quote the link.
link='' link_outside=''
make_link() {
  local words="$folder/pids/link.words" line='' second=''
  rm -f -- "$words"
  mkfifo "$words"
  (apart HOME="$here/central" "$here/bin/foldbots-server" pair --config "$here/central.json") </dev/null >"$words" 2>"$folder/logs/link.log" &
  exec 3<"$words"
  rm -f -- "$words"
  IFS= read -r -t 30 line <&3 && IFS= read -r -t 30 second <&3 || true
  (apart cat) <&3 >/dev/null 2>&1 &
  exec 3<&-
  line="${line##* }"
  [[ "$line" =~ ^http://127\.0\.0\.1:$page_port/pair#[A-Za-z0-9_-]+$ ]] || {
    say "No link was made:" >&2
    last_lines link 5 >&2
    return 1
  }
  link="$line" link_outside=
  second="${second##* }"
  if [[ "$second" = */pair#"${link#*#}" ]] && is_address "${second%%/pair#*}"; then link_outside="$second"; fi
}

print_link() {
  if [ -n "$link_outside" ]; then
    say "The two links below are one: together they let in one device, once, in the next 5 minutes. For another: $ME link"
    say "On another device, with Tailscale on there: $link_outside"
    say "On this computer, the last line."
    say "ready: $link"
    return
  fi
  say "The link below lets in one device, once, in the next 5 minutes. For another: $ME link"
  say "On another device, first run there: ssh -L $page_port:127.0.0.1:$page_port $(id -un)@THIS-COMPUTER"
  say "ready: $link"
}

# What is looked at before anything starts.
may_start() {
  local own="$folder/engine-home/.local/bin" piece pid
  # A piece that ended by itself a moment ago may still have its port, and so may what `stop` saw still ending.
  for piece in $PIECES ending; do
    for pid in $(noted "$piece"); do within 15 gone "$pid" || true; done
  done
  check_ports
  [ -z "$(ls -A -- "$own" 2>/dev/null)" ] ||
    fail "There are programs in $own, and T3 Code would run them $(outside). Nothing was started. This script puts none there. Look at what they are, and delete that folder."
}

# Starts the three pieces of the version in use. No device can reach the first two, so until the page's
# service listens nobody can write anything, and until just before that `current` can name another version.
start_pieces() {
  # Whatever starts it, a `stop` from before counts no more.
  rm -f -- "$folder/stopped"
  say "Starting T3 Code..."
  start_engine
  session engine-node orchestration:read orchestration:operate settings:write providers:manage
  take_back_sessions
  say "Starting the node service..."
  # Every way a version comes to run goes through here, `back` and the way back after an update too.
  use_never || fail "$folder/never could not be read again. Is the disk full? The node service was not started, since the app could then give a bot a folder that you closed."
  launch node "$here/bin/foldbots-node" "$here/node.json"
  began node '^foldbots-node: ready$'
  still_up engine node
  step started
  set_current "$version"
  step renamed
  say "Starting the page's service..."
  start_server
  step listening
}

all_run() {
  local piece
  for piece in $PIECES; do piece_pid "$piece" >/dev/null || return 1; done
}

start() {
  need_set_up
  [ -e "$updates/from" ] || note_source
  # Here the owner's PATH is there, and an update that the app asks for has none.
  find_mise
  read_state
  # An update that was killed in its last steps leaves a part of a version.
  if [ "${state[phase]}" = changing ] && ! all_run; then stop_all || fail "The lines above are what a killed update left. Stop it first: $ME stop"; fi
  if ! none_marked; then
    need_all
    if ! piece_pid updater >/dev/null; then
      start_updater
      say "The updater had ended, and runs again."
    fi
    # An update can have been cut off when all of this ran already.
    mend || fail "A part of the test ended. Stop it all, and start again: $ME stop, and then $ME start"
    fail "The test is running already. For another link: $ME link. To see what runs: $ME status. To end it: $ME stop"
  fi
  may_start
  note_typed || fail "$folder/never could not be written. Is the disk full? Nothing was started."
  ! on_trial || start_on_trial
  # An SSH connection that drops is one of these too.
  trap 'cut_short 130' INT TERM HUP PIPE
  trap 'cut_short "$?"' EXIT
  start_pieces
  make_link || did_not_start server "It runs, and made no link."
  still_up engine node server
  it_ran
  settle
  start_updater
  say_limits
  print_link
  trap - INT TERM HUP PIPE EXIT
}

# Ends with what to type, unless all three pieces run.
need_all() {
  local piece up='' down=''
  for piece in $PIECES; do
    if piece_pid "$piece" >/dev/null; then up+=", $(title "$piece")"; else down+=", $(title "$piece")"; fi
  done
  [ -n "$down" ] || return 0
  [ -n "$(marked)" ] || fail "The test is not running. Start everything: $ME start"
  up="${up:-, only what an earlier start left}"
  fail "Only a part of the test runs. Running: ${up:2}. Not running: ${down:2}. Stop it all, and start again: $ME stop, and then $ME start"
}

need_server() {
  need_set_up
  piece_pid server >/dev/null || need_all
}

restart_server() {
  need_server
  stop_piece server
  start_server
  say "The page's service started again. A page that is open connects by itself. A link that was not used yet is gone: $ME link makes another."
}

# --- status, stop, clean ---------------------------------------------------------------------------

# For a command that goes on to its end when the connection drops, though its words reach nobody.
finish_alone() {
  trap '' HUP PIPE
  say() { printf '%s\n' "$*" 2>/dev/null || true; }
}

status() {
  local piece pid
  need_set_up
  show_version
  say_wall
  say_limits
  show_autostart
  show_update
  for piece in $PIECES updater; do
    if pid="$(piece_pid "$piece")"; then
      say "$(title "$piece"): running, for $(ps -o etime= -p "$pid" | tr -d ' ')"
    elif [ -e "$folder/pids/$piece" ]; then
      say "$(title "$piece"): not running. It ended by itself"
    else
      say "$(title "$piece"): not running"
    fi
    [ ! -e "$folder/logs/$piece.log" ] || last_lines "$piece" 6
  done
}

stop() {
  finish_alone
  need_folder
  # First, since it starts what an update left stopped.
  end_all "$UPDATER"
  rm -f -- "$folder/pids/updater"
  # For `at_boot`: a second login, with the computer on all along, starts nothing again.
  boot_id >"$folder/stopped" 2>/dev/null || true
  none_carries "$UPDATER" || fail "The updater does not end. Run it once more: $ME stop"
  # One that was killed while it prepared. A change that was cut off is what `start` puts right.
  read_state
  case "${state[phase]}" in looking | fetching | building) settle ;; esac
  if stop_all; then
    if no_wall; then
      say "Stopped: no process of yours that can be seen from here, and no mount of the test, is left. What a bot started with sudo, whoever it runs as, or had systemd or a container start, cannot be seen, and may go on."
    else
      say "Stopped: no process and no mount of the test is left."
    fi
  else
    fail "The lines above are what is left. Run it once more: $ME stop"
  fi
}

clean() {
  local answer="$yes"
  finish_alone
  need_folder
  stop
  say "What is in $folder:"
  du -sh -- "$folder"/* 2>/dev/null | sed 's/^/  /' || true
  say "The bot's work is in $folder/bots/$BOT/project. Copy what you want to keep before you go on."
  if [ -z "$answer" ]; then
    [ -t 0 ] || fail "Nothing was deleted. With no terminal to ask on, say it with: $ME clean --yes"
    read -r -p "Delete all of it? Type yes: " answer || true
    [ "$answer" = yes ] || fail "Nothing was deleted."
  fi
  ! unit_is_ours || remove_unit
  # A bot can close a folder of its own. Neither of these follows a link or leaves this disk.
  chmod -R u+rwX -- "$folder" 2>/dev/null || true
  rm -rf --one-file-system -- "$folder"
  [ ! -e "$folder" ] || fail "Something in $folder could not be deleted. See the lines above."
  if no_wall; then
    say "Deleted $folder. This script touched nothing else of yours. What the bots did in other places stays, and so does what Claude Code wrote down of their conversations, in its own folder."
  else
    say "Deleted $folder. Your own Claude Code, its login and your projects were not touched."
  fi
  [ ! -d "$home/FoldBots" ] || say "Not deleted: $home/FoldBots. What the bots made in the app did there is yours."
}

# --- Starting with the computer ----------------------------------------------------------------------

# `autostart` writes a unit of the user's own systemd, with nothing as root. The unit runs the copy of this
# script that is in boot/, which no update deletes, with `at-boot`. That one gives `start` to the script of
# the version that runs then, as a typed `start` does.
#
# The unit is over once `start` is, and what it started stays in it: RemainAfterExit. It never tries again by
# itself. OOMPolicy keeps a build or a bot that ran out of memory from taking all the rest with it.
UNIT=foldbots-first-bot.service
units="${XDG_CONFIG_HOME:-$home/.config}/systemd/user"

has_systemd() { command -v systemctl >/dev/null && systemctl --user show -p Version >/dev/null 2>&1; }
# Whether the user's services start when the computer does, and go on with nobody logged in.
lingers() { [ "$(loginctl show-user "$(id -un)" -p Linger --value 2>/dev/null)" = yes ]; }
boot_id() { cat /proc/sys/kernel/random/boot_id; }
# The boot that file $1 of the test folder was written in.
boot_of() { cat -- "$folder/$1" 2>/dev/null || true; }

# The folder of the test that the unit there is starts. Nothing, when there is none.
unit_test() { sed -n 's/^# test=//p' "$units/$UNIT" 2>/dev/null || true; }
unit_is_ours() { [ "$(unit_test)" = "$folder" ]; }
unit_is_on() { unit_is_ours && [ -f "$folder/boot/first-bot.sh" ] && systemctl --user is-enabled --quiet "$UNIT" 2>/dev/null; }

# Text $1 as systemd reads it between double quotes. In the words of a command, a dollar is doubled too.
quoted() {
  local text="${1//\\/\\\\}"
  text="${text//\"/\\\"}"
  printf '"%s"' "${text//%/%%}"
}

when_it_starts() {
  if lingers; then
    say "It starts when this computer starts."
  else
    say "It starts when you log in to this computer, not before, and logging out of your last session stops it. To have it start with the computer and stay, run this yourself: loginctl enable-linger. From then on all the services of your user run from the start of the computer, with nobody logged in."
  fi
}

show_autostart() {
  local other
  if ! has_systemd; then
    say "Start with the computer: this computer has no systemd for your user, so FoldBots cannot start by itself with it."
  elif unit_is_on; then
    say "Start with the computer: on. $(when_it_starts)"
    if [ -e "$updates/outside" ]; then
      say "The computer does not start it until you have started it yourself once, for the reason that follows."
    elif systemctl --user is-failed --quiet "$UNIT" 2>/dev/null && ! [ "$folder/started" -nt "$folder/booted" ]; then
      say "The last time the computer started it, it did not start. What it said then, from $folder/logs/boot.log:"
      [ ! -f "$folder/logs/boot.log" ] || last_lines boot 15
    elif [ "$(boot_of booted)" != "$(boot_id)" ] && [ "$(boot_of started)" != "$(boot_id)" ]; then
      # Its folder was not there when systemd looked, on a disk that was mounted later, and it says no word of that.
      say "The computer did not start it since it started. If $folder is on another disk, that was not there in time."
    fi
  else
    other="$(unit_test)"
    if [ -n "$other" ] && [ "$other" != "$folder" ]; then
      say "Start with the computer: off. It is on for the test at $other."
    else
      say "Start with the computer: off. To turn it on: $ME autostart"
    fi
  fi
}

# Takes the unit away. What runs goes on.
remove_unit() {
  if has_systemd; then
    systemctl --user disable --quiet "$UNIT" >/dev/null 2>&1 || true
    systemctl --user reset-failed "$UNIT" >/dev/null 2>&1 || true
  fi
  rm -f -- "$units/default.target.wants/$UNIT" "$units/$UNIT"
  ! has_systemd || systemctl --user daemon-reload >/dev/null 2>&1 || true
}

autostart() {
  local other file
  other="$(unit_test)"
  if [ "$asked" = off ]; then
    if unit_is_ours; then
      remove_unit
      say "FoldBots does not start by itself any more. What runs now goes on."
    else
      say "FoldBots of this test did not start by itself. Nothing was changed."
    fi
    return
  fi
  has_systemd || fail "This computer has no systemd for your user, so FoldBots cannot start by itself with it. Nothing was changed."
  need_set_up
  [ -z "$other" ] || [ "$other" = "$folder" ] || [ ! -d "$other" ] ||
    fail "Another test starts with the computer: $other. Nothing was changed. Turn that off first: FOLDBOTS_TEST=$(printf %q "$other") $ME autostart off"
  # The script of the version that runs writes down a `stop` and says in `status` that this is on.
  grep -q '^autostart()' "$(script_of "$version")" ||
    fail "The version that runs is from before \`autostart\`. Nothing was done. Get a newer one first: $ME update"
  [[ "$folder$home" != *[[:cntrl:]]* ]] || fail "The test folder's path holds a character that cannot be written in a file."
  mkdir -p "$folder/boot" "$units"
  for file in first-bot.sh first-bot-update.sh first-bot-updater.sh; do place "$(dirname -- "$self")/$file" "$folder/boot/$file"; done
  # What the computer did not do before this counts for nothing.
  boot_id >"$folder/booted" 2>/dev/null || true
  write "$units/$UNIT" <<END || fail "$units/$UNIT could not be written. Is the disk full?"
# Written by $ME autostart. \`autostart off\` and \`clean\` delete it.
# test=$folder
[Unit]
Description=FoldBots
ConditionPathExists=${folder//%/%%}/boot/first-bot.sh

[Service]
Type=exec
RemainAfterExit=yes
Restart=no
OOMPolicy=continue
# systemd would have all of it, the bot too, go on after a broken pipe, as no terminal does.
IgnoreSIGPIPE=no
Environment=$(quoted "FOLDBOTS_TEST=$folder") $(quoted "FOLDBOTS_TEST_HOME=$home")
ExecStart=$(quoted "${BASH//\$/\$\$}") $(quoted "${folder//\$/\$\$}/boot/first-bot.sh") at-boot

[Install]
WantedBy=default.target
END
  to_disk "$folder/boot" "$units"
  if ! systemctl --user daemon-reload || ! systemctl --user enable --quiet "$UNIT"; then
    remove_unit
    fail "Your systemd did not take the unit, so FoldBots does not start by itself. Its own words are above."
  fi
  say "FoldBots now starts by itself. Nothing was started just now. $(when_it_starts) To undo it: $ME autostart off"
}

# What the unit runs. What `start` says goes to a log of the test, without the links, which let a device in:
# to the journal goes one sentence.
at_boot() {
  local now words="$folder/pids/boot.words" log="$folder/logs/boot.log" code=0
  need_folder
  # It ran in this boot, whatever it does now.
  boot_id >"$folder/booted" 2>/dev/null || true
  # A start would run again what T3 Code found outside the walls, so this one is the owner's. See `may_try`.
  if [ -e "$updates/outside" ]; then
    say "FoldBots was not started: T3 Code found a program $(outside). See \`$ME status\`."
    return
  fi
  if [ "$(boot_of stopped)" = "$(boot_id)" ]; then
    say "FoldBots was stopped since the computer started, so it stays stopped."
    return
  fi
  now="$(current)" || exit 1
  "$BASH" "$(script_of "$now")" start </dev/null >"$words" 2>&1 || code=$?
  sed -e '/pair#/d' -e '/^The link below /d' -e '/^The two links below /d' -e '/^On this computer, the last line/d' \
    -e '/^On another device, first run there/d' "$words" 2>/dev/null >"$log" ||
    say "What FoldBots said could not be written to $log. Is the disk full?"
  rm -f -- "$words" || true
  # 130 and 143 are a `start` that was told to end, as `stop` does. One that was typed at the same moment,
  # or that ran already, is no failure either.
  case "$code" in
    0) say "FoldBots started." ;;
    130 | 143) say "FoldBots was stopped while it started." ;;
    *)
      if (need_set_up && all_run); then
        say "FoldBots runs already."
      else
        fail "FoldBots did not start. What it said is in $log, and \`$ME status\` shows it."
      fi
      ;;
  esac
}

# shellcheck source=scripts/first-bot-update.sh
source "$(dirname -- "$self")/first-bot-update.sh"
# shellcheck source=scripts/first-bot-updater.sh
source "$(dirname -- "$self")/first-bot-updater.sh"

case "$command" in
  link | status) hand_over ;;
  address) if [ -n "$asked" ]; then in_turn; else hand_over; fi ;;
  start | stop | restart-server | update | back | clean) in_turn ;;
  # It does not hand over: to turn it off has to work whatever version runs, and with no folder there.
  autostart) if [ "$asked" != off ] || is_ours; then need_folder && take_lock; fi ;;
esac
# Here, and in no other place, what `setup` wrote down of the wall is read: exactly this word, or there is one.
if is_ours && [ "$(remembered wall)" = none ]; then wall=none; fi
case "$command" in
  setup) setup ;;
  start) start ;;
  link) need_server && make_link && print_link ;;
  restart-server) restart_server ;;
  address) address ;;
  update) update ;;
  back) back ;;
  status) status ;;
  autostart) autostart ;;
  at-boot) at_boot ;;
  stop) stop ;;
  clean) clean ;;
  version-make) version_make "$asked" ;;
  version-start) version_start "$asked" ;;
  updater) updater ;;
  -h | --help | help) usage ;;
  *) usage >&2; exit 2 ;;
esac

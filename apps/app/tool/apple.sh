#!/usr/bin/env bash
# What the scripts that build for the owner's own Mac and iPhone share: whose Apple team signs, and whether it did.
#
# The team is of whoever builds, and this repository is public: it is never in the project. It is the one line of
# ~/.config/foldbots/apple-team, which nobody else may read (mode 600). With no such file there is no team, and none is
# ever guessed: a Mac may hold teams of others. Nothing here says the id, not even in an error.
apple_team_file="$HOME/.config/foldbots/apple-team"

stop() { printf 'FAIL %s\n' "$@" >&2; exit 1; }
# Nothing is wrong, and the same may go through later. tool/mac_follow.sh tells it apart by the status.
not_now() { printf 'FAIL %s\n' "$@" >&2; exit 75; }

# Puts the team in $apple_team, or nothing when this Mac names none. A file that is not as it has to be is no "none".
read_apple_team() {
  apple_team=
  [ -e "$apple_team_file" ] || [ -L "$apple_team_file" ] || return 0
  [ -f "$apple_team_file" ] && [ ! -L "$apple_team_file" ] && [ "$(stat -f '%Lp %u' "$apple_team_file")" = "600 $(id -u)" ] ||
    stop "$apple_team_file has to be a file of yours that nobody else reads: chmod 600 $apple_team_file"
  apple_team="$(cat "$apple_team_file")"
  [[ "$apple_team" =~ ^[A-Z0-9]{10}$ ]] ||
    stop "$apple_team_file has to have one line, the id of your team: ten capital letters and digits"
}

# signed_by <team or nothing> <bundle>: the bundle and each framework in it are signed by that team; or, with none, ad hoc.
signed_by() {
  local part signed
  for part in "$2" "$2"/Contents/Frameworks/* "$2"/Frameworks/*; do
    [ -e "$part" ] || continue
    signed="$(codesign -dv "$part" 2>&1)" || return 1
    if [ -n "$1" ]; then
      grep -qx "TeamIdentifier=$1" <<<"$signed" || return 1
    else
      grep -qx 'Signature=adhoc' <<<"$signed" && grep -qx 'TeamIdentifier=not set' <<<"$signed" || return 1
    fi
  done
}

# check_signed <team or nothing> <bundle>: stops unless that is who signed it, with its seal whole.
check_signed() {
  signed_by "$1" "$2" || stop "the build is not signed by the team that this Mac names, or by none when it names none. It was not installed"
  quietly "the signature of the build is not whole. It was not installed" codesign --verify --deep --strict "$2"
}

# quietly <what went wrong> <command...>: what Flutter, Xcode and the iPhone say may name the owner's certificate, profile
# and devices. It goes to a file that only the owner reads, and one line says that it failed.
log="$HOME/Library/Logs/FoldBots/$(basename "$0" .sh).log"
quietly() {
  local wrong="$1"
  shift
  "$@" >>"$log" 2>&1 </dev/null || stop "$wrong. What was said is in $log, with names and ids of yours: read it before you show it"
}

# One run at a time, of either script and from any checkout: they share the build's folder and the owner's applications.
# The lock is a link that leads to the number of its process, so it is made and marked in one step. It is given back however
# the script ends, but for a kill -9 or a power cut. clean_up is the script's own.
lock="$HOME/Applications/.foldbots-trial.lock"
has_lock=
clean_up() { :; }
at_exit() {
  [ -n "$has_lock" ] || return 0
  clean_up
  rm -f "$lock"
}
# In a folder of that name, which is the lock of an older version, `ln` would make its link and say that all is well.
make_lock() { [ ! -d "$lock" ] && ln -s "$$" "$lock" 2>/dev/null; }
# nobody_has <lock>: its process is not there, or is another program that got the number. The folder says no number, so there
# no other run of a script may be going at all.
nobody_has() {
  local owner
  if [ -L "$1" ]; then
    owner="$(readlink "$1")"
    [ "$owner" = $$ ] || [[ "$(ps -p "$owner" -o command= 2>/dev/null)" != *_trial.sh* ]]
  else
    ! ps -axo pid=,ppid=,command= | awk -v me=$$ '$1 != me && $2 != me && /_trial\.sh/ && !/awk/ { found = 1 } END { exit !found }'
  fi
}
# Of those that find such a lock at once, the one that makes the second lock looks again and takes the first away. So nobody
# takes away one that was just made. Then all may have it, as if there had been none.
take_over() {
  local taken=
  if ! ln -s "$$" "$lock.taking" 2>/dev/null; then
    ! nobody_has "$lock.taking" || rm -f "$lock.taking"
    return 1
  fi
  if nobody_has "$lock"; then
    rm -rf "$lock"
    ! make_lock || taken=yes
  fi
  rm -f "$lock.taking"
  [ -n "$taken" ]
}
take_lock() {
  mkdir -p "$HOME/Applications" "$(dirname "$log")"
  trap at_exit EXIT
  trap 'exit 1' INT TERM HUP
  make_lock || take_over || not_now "another run is going, and has $lock. Try again when it has ended"
  has_lock=yes
  rm -f "$log"
  (umask 077 && : >"$log")
}

# Flutter hands the variables of this name to Xcode as settings, and Xcode itself reads the file of the other. Nothing of
# the environment gets there.
unset "${!FLUTTER_XCODE_@}" XCODE_XCCONFIG_FILE

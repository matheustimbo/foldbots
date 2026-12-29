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
# It is given back however the script ends, but for a kill -9. clean_up is the script's own.
lock="$HOME/Applications/.foldbots-trial.lock"
has_lock=
clean_up() { :; }
at_exit() {
  [ -n "$has_lock" ] || return 0
  clean_up
  rm -rf "$lock"
}
# A lock that is older than the last start of this computer is of nobody: a laptop loses power. Of two that find it so, the
# one that makes the folder in it has it, and that also makes it a lock of now. The folder has the start in its name, for
# the one who took it over may lose power too.
take_over() {
  local started
  started="$(sysctl -n kern.boottime 2>/dev/null | sed -n 's/^{ sec = \([0-9][0-9]*\),.*/\1/p')"
  [ -n "$started" ] && [ "$(stat -f %m "$lock" 2>/dev/null || echo "$started")" -lt "$started" ] &&
    mkdir "$lock/after-$started" 2>/dev/null
}
take_lock() {
  mkdir -p "$HOME/Applications" "$(dirname "$log")"
  trap at_exit EXIT
  trap 'exit 1' INT TERM HUP
  mkdir "$lock" 2>/dev/null || take_over ||
    not_now "another run is going. If there is none, one was killed: rm -r '$lock' and run this again, which puts back an app that it had moved away"
  has_lock=yes
  rm -f "$log"
  (umask 077 && : >"$log")
}

# Flutter hands the variables of this name to Xcode as settings, and Xcode itself reads the file of the other. Nothing of
# the environment gets there.
unset "${!FLUTTER_XCODE_@}" XCODE_XCCONFIG_FILE

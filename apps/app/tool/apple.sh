#!/usr/bin/env bash
# What the scripts that build for the owner's own Mac and iPhone share: whose Apple team signs, and whether it did.
#
# The team is of whoever builds, and this repository is public: it is never in the project. It is the one line of
# ~/.config/foldbots/apple-team, which nobody else may read (mode 600). With no such file there is no team, and none is
# ever guessed: a Mac may hold teams of others. Nothing here says the id, not even in an error.
apple_team_file="$HOME/.config/foldbots/apple-team"

stop() { printf 'FAIL %s\n' "$@" >&2; exit 1; }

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

# What comes through, with no team in it: Flutter and Xcode say it as they build.
without_team() { if [ -n "$apple_team" ]; then sed "s/$apple_team/<team>/g"; else cat; fi; }

# Flutter hands the variables of this name to Xcode as settings. None of the environment gets there.
unset "${!FLUTTER_XCODE_@}"

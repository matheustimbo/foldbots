#!/bin/bash
# A stand-in for Claude Code, of the lab's own making. T3 Code starts it as the `claude` binary of
# one provider instance and talks to it in stream-json lines. It calls no model and opens no
# connection: it writes the lines the test wrote for it, and runs only the shell and the lab's
# tools.
#
# A turn whose text ends in `lab-play:<name>` plays the file `<name>.play` beside this script, one
# step per line. Only the end counts: the stand-in keeps no conversation, so after a restart T3 Code
# writes the old one into the next prompt, old plays and all.
#
#   {...}     write this line, with @SESSION@ and @UUID@ filled in
#   ?         wait until T3 Code answers one of the stand-in's own requests
#   ~name     wait until the file `name` is there, beside this script
#   =name     the same, and read nothing T3 Code sends meanwhile
#   !         exit at once, as a provider that crashed
#
# T3 Code's interrupt ends a play with the result Claude Code gives then. A turn that plays
# nothing is answered at once.
#
# It notes in `received.jsonl` what T3 Code sent, never a whole line: `mcp_set_servers` carries a
# bearer token. It notes how it was started (only the arguments about permissions), the subtype
# of each control request, that a user message came, and in full each answer to a request of its
# own. What it did not expect, it names in `unexpected.log`, and the lab fails the test.
export LC_ALL=C
here=$(dirname "$0")
log="$here/received.jsonl"
note() { printf '%s\n' "$1" >>"$log"; }
unexpected() { printf '%s\n' "$1" >>"$here/unexpected.log"; }
# A value safe to name in a log: its letters, digits, and a few marks, at most 64 of them.
named() { printf '%s' "$1" | tr -cd 'A-Za-z0-9/_.:=-' | head -c 64; }

session=00000000-0000-4000-8000-000000000000
mode=default
kept=true
started=
before=
for arg; do
  # An argument's value comes behind `=` or as the next argument.
  case "$before" in --session-id | --resume | --permission-mode) arg="$before=$arg" ;; esac
  case "$arg" in
    --version) echo "2.1.354 (Claude Code)"; exit 0 ;;
    --session-id=* | --resume=*) session=${arg#*=} ;;
    --permission-mode=*) mode=$(named "${arg#*=}") ;;
    --no-session-persistence) kept=false ;;
    -p | --print) unexpected "print mode" ;;
  esac
  case "$arg" in
    --permission-mode) ;;
    --permission-* | --allow-dangerously-skip-permissions | --dangerously-skip-permissions)
      started+=",\"$(named "$arg")\"" ;;
  esac
  before=$arg
done
note "{\"started\":[${started#,}],\"kept\":$kept}"

uuid() { local id; read -r id </proc/sys/kernel/random/uuid; printf '%s' "$id"; }
send() {
  local line=${1//@SESSION@/$session}
  while [[ $line == *@UUID@* ]]; do line=${line/@UUID@/$(uuid)}; done
  printf '%s\n' "$line"
}
usage='"usage":{"input_tokens":1,"output_tokens":1},"modelUsage":{},"permission_denials":[]'
common='"duration_ms":1,"duration_api_ms":1,"num_turns":1,"total_cost_usd":0'
# Each turn begins with the line that names the session. T3 Code takes a session for one it can
# resume only once it read that line.
begun() {
  send "{\"type\":\"system\",\"subtype\":\"init\",\"cwd\":\"\",\"tools\":[],\"mcp_servers\":[],\"model\":\"lab\",\"permissionMode\":\"$mode\",\"slash_commands\":[],\"apiKeySource\":\"none\",\"claude_code_version\":\"2.1.354\",\"output_style\":\"default\",\"agents\":[],\"skills\":[],\"plugins\":[],\"capabilities\":[],\"session_id\":\"@SESSION@\",\"uuid\":\"@UUID@\"}"
}
finished() {
  send "{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false,$common,\"result\":\"ok\",\"stop_reason\":\"end_turn\",$usage,\"session_id\":\"@SESSION@\",\"uuid\":\"@UUID@\"}"
}
interrupted() {
  send "{\"type\":\"result\",\"subtype\":\"error_during_execution\",\"is_error\":true,$common,\"stop_reason\":null,\"terminal_reason\":\"aborted_tools\",\"errors\":[],$usage,\"session_id\":\"@SESSION@\",\"uuid\":\"@UUID@\"}"
}

steps=()
at=0
# Goes on with the play until a step has to wait.
play() {
  local step
  while [ "$at" -lt "${#steps[@]}" ]; do
    step=${steps[at]}
    case "$step" in
      '?') return ;;
      '~'*) [ -e "$here/${step#\~}" ] || return ;;
      '='*) until [ -e "$here/${step#=}" ]; do sleep 0.05; done ;;
      '!') exit 3 ;;
      *) send "$step" ;;
    esac
    at=$((at + 1))
  done
}

take() {
  local line=$1 id='' subtype=''
  [[ $line =~ \"request_id\":\"([^\"]*)\" ]] && id=${BASH_REMATCH[1]}
  case "$line" in
    *'"type":"control_request"'*)
      [[ $line =~ \"subtype\":\"([^\"]*)\" ]] && subtype=${BASH_REMATCH[1]}
      note "{\"control\":\"$(named "$subtype")\"}"
      send "{\"type\":\"control_response\",\"response\":{\"subtype\":\"success\",\"request_id\":\"$id\",\"response\":{\"commands\":[],\"models\":[],\"added\":[],\"removed\":[],\"errors\":{}}}}"
      if [ "$subtype" = interrupt ] && [ "$at" -lt "${#steps[@]}" ]; then
        steps=() at=0
        interrupted
      fi ;;
    *'"type":"control_response"'*)
      note "{\"answer\":$line}"
      if [ "${steps[at]:-}" = '?' ]; then at=$((at + 1)); play
      else unexpected "an answer to $(named "$id") that no step waits for"; fi ;;
    *'"type":"control_cancel_request"'*) note '{"cancel":true}' ;;
    *'"type":"user"'*)
      note '{"user":true}'
      case "$line" in *'"type":"image"'*'"media_type":"image/png"'*'iVBORw0KGgoAAAANSUhEUgAAAAEAAAAB'*) note '{"png":true}' ;; esac
      # T3 Code put something of its own at the end, for a link it found in the message.
      case "$line" in *'<assistant_citations>'* | *'<t3_context '*) note '{"opened":true}' ;; esac
      # It made a block of its own of a skill it found named in the message.
      case "$line" in *'"type":"text","text":"/'*) note '{"skill":true}' ;; esac
      if [ "$at" -lt "${#steps[@]}" ]; then unexpected "a user message in a running play"; fi
      steps=() at=0
      begun
      if [[ $line =~ lab-play:([a-z0-9-]+)\" ]]; then
        if ! [ -e "$here/${BASH_REMATCH[1]}.play" ]; then unexpected "no play ${BASH_REMATCH[1]}"; fi
        while IFS= read -r step; do steps+=("$step"); done <"$here/${BASH_REMATCH[1]}.play"
        play
      else
        finished
      fi ;;
    *) unexpected "a line of no known type" ;;
  esac
}

# Reads in short turns, since a play can wait for a file. A line cut by the turn's end is kept.
buffer=
while :; do
  if IFS= read -r -t 0.1 part; then
    take "$buffer$part"
    buffer=
  else
    [ $? -gt 128 ] || exit 0
    buffer+=$part
    play
  fi
done

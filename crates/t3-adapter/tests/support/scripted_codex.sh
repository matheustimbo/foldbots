#!/bin/bash
# A stand-in for the Codex app server, of the lab's own making. T3 Code starts it as the
# `codex` binary of one provider instance. It calls no model and opens no connection: it reads
# T3 Code's JSON-RPC lines on stdin, writes canned answers on stdout, and runs only the shell and
# the lab's tools. It notes in `received.jsonl` beside it the method of every line it reads, and
# the result of each answer to one of its own asks. It writes no other part of a line: T3 Code's
# `thread/start` carries a bearer token for T3 Code's MCP server, which the stand-in only notes
# came (`"credential":true`).
#
# Anything it did not expect, it names in `unexpected.log` beside it, and the lab fails the test.
# It names methods and ids, never a line's content.
#
# A turn whose text holds `lab-ask:<kind>` makes it ask T3 Code one request of that kind and wait.
# When T3 Code answers, the turn completes. Kinds: command, file-change, question.
export LC_ALL=C
here=$(dirname "$0")
log="$here/received.jsonl"
unexpected() { printf '%s\n' "$1" >>"$here/unexpected.log"; }

for arg; do
  case "$arg" in
    --version) echo "codex-cli 0.179.0"; exit 0 ;;
    app-server) mode=serve ;;
  esac
done
if [ "${mode:-}" != serve ]; then
  unexpected "arguments without app-server ($# of them)"
  exit 2
fi

# The raw JSON value of each key of the object $1 goes to top[key]: the object's own keys, never
# one nested in a value or written inside a string. An empty key, which JSON allows and bash
# cannot store, is read past. It fails, with top empty, on anything but one JSON object.
# `grep -o` cuts the text into JSON tokens, one per line, and the loop reads each once.
declare -A top
parse() {
  top=()
  local token key value depth=0 state=start
  while IFS= read -r token; do
    case $state in
      start) [ "$token" = '{' ] || break; depth=1; state=key ;;
      key)
        case $token in
          '}') state='done' ;;
          '"'*) key=${token:1:${#token}-2}; state='colon' ;;
          *) break ;;
        esac ;;
      colon) [ "$token" = : ] || break; value=; state=value ;;
      value)
        case $token in
          '{' | '[') depth=$((depth + 1)) ;;
          '}' | ']' | ,)
            if [ "$depth" -eq 1 ]; then
              [ -n "$value" ] && [ "$token" != ']' ] || break
              [ -z "$key" ] || top[$key]=$value
              if [ "$token" = , ]; then state=key; else state='done'; fi
              continue
            fi
            [ "$token" = , ] || depth=$((depth - 1)) ;;
        esac
        value+=$token ;;
      *) state=bad; break ;;
    esac
  done < <(printf '%s' "$1" | grep -oE '"([^"\\]|\\.)*"|[][{}:,]|[^][{}:,"[:space:]]+')
  [ "$state" = 'done' ] || { top=(); return 1; }
}
# A value safe to name in a log: its letters, digits, and a few marks, at most 64 of them.
named() { printf '%s' "$1" | tr -cd 'A-Za-z0-9/_.:-' | head -c 64; }

send() { printf '%s\n' "$1"; }
answer() { send "{\"id\":$1,\"result\":$2}"; }
refuse() { send "{\"id\":$1,\"error\":{\"code\":-32601,\"message\":\"not supported by the lab stand-in\"}}"; }
turn() { printf '{"id":%s,"items":[],"status":"%s"}' "$1" "$2"; }
completed() { send "{\"method\":\"turn/completed\",\"params\":{\"threadId\":$1,\"turn\":$(turn "$2" "$3")}}"; }

threads=0
turns=0
asks=0
while IFS= read -r line; do
  parse "$line"
  method=${top[method]} id=${top[id]} params=${top[params]} result=${top[result]}
  parse "$params"
  if [ -n "$method" ]; then
    credential=
    case "$line" in *'"Authorization"'*) credential=',"credential":true' ;; esac
    printf '{"method":"%s"%s}\n' "$(named "$method")" "$credential" >>"$log"
  fi
  case "$method" in
    '"initialize"')
      answer "$id" "{\"codexHome\":\"$here/home\",\"platformFamily\":\"unix\",\"platformOs\":\"linux\",\"userAgent\":\"codex_cli_rs/0.179.0 (lab stand-in)\"}" ;;
    '"initialized"') ;;
    '"account/read"') answer "$id" '{"account":null,"requiresOpenaiAuth":false}' ;;
    '"model/list"') answer "$id" '{"data":[]}' ;;
    '"config/read"') answer "$id" '{"config":{},"origins":{}}' ;;
    '"skills/list"') answer "$id" '{"data":[]}' ;;
    # T3 Code asks these too, and goes on when they are refused.
    '"configRequirements/read"' | '"thread/name/set"' | '"thread/sample"') [ -z "$id" ] || refuse "$id" ;;
    '"thread/start"')
      threads=$((threads + 1))
      answer "$id" "{\"approvalPolicy\":\"on-request\",\"approvalsReviewer\":\"user\",\"cwd\":\"$here\",\"model\":\"lab\",\"modelProvider\":\"lab\",\"sandbox\":{\"type\":\"dangerFullAccess\"},\"thread\":{\"cliVersion\":\"0.179.0\",\"createdAt\":0,\"cwd\":\"$here\",\"ephemeral\":false,\"id\":\"lab-thread-$threads\",\"modelProvider\":\"lab\",\"preview\":\"\",\"projectId\":null,\"sessionId\":\"lab-session-$threads\",\"source\":\"appServer\",\"status\":{\"type\":\"idle\"},\"turns\":[],\"updatedAt\":0}}" ;;
    '"turn/start"')
      turns=$((turns + 1))
      thread=${top[threadId]}
      current="\"lab-turn-$turns\""
      if [ -z "$thread" ]; then
        unexpected "turn/start without a threadId"
        refuse "$id"
        continue
      fi
      answer "$id" "{\"turn\":$(turn "$current" inProgress)}"
      send "{\"method\":\"turn/started\",\"params\":{\"threadId\":$thread,\"turn\":$(turn "$current" inProgress)}}"
      kind=$(printf '%s' "${top[input]}" | grep -o 'lab-ask:[a-z-]*' | head -n 1 | sed 's/^lab-ask://')
      asks=$((asks + 1))
      eval "ask_thread_$asks=\$thread; ask_turn_$asks=\$current; ask_open_$asks=1"
      common="\"threadId\":$thread,\"turnId\":$current,\"itemId\":\"lab-item-$asks\""
      case "$kind" in
        command)
          send "{\"id\":\"lab-ask-$asks\",\"method\":\"item/commandExecution/requestApproval\",\"params\":{$common,\"startedAtMs\":0,\"command\":\"printf lab\",\"cwd\":\"$here\",\"reason\":\"The lab asks to run a command.\"}}" ;;
        file-change)
          send "{\"id\":\"lab-ask-$asks\",\"method\":\"item/fileChange/requestApproval\",\"params\":{$common,\"startedAtMs\":0,\"reason\":\"The lab asks to change a file.\"}}" ;;
        question)
          send "{\"id\":\"lab-ask-$asks\",\"method\":\"item/tool/requestUserInput\",\"params\":{$common,\"isBlocking\":true,\"questions\":[{\"id\":\"color\",\"header\":\"Color\",\"question\":\"Which color does the lab paint?\",\"options\":[{\"label\":\"Red\",\"description\":\"Paint it red.\"},{\"label\":\"Blue\",\"description\":\"Paint it blue.\"}]}]}}" ;;
        '')
          eval "ask_open_$asks="
          completed "$thread" "$current" completed ;;
        *)
          unexpected "turn/start asks an unknown kind $(named "$kind")"
          eval "ask_open_$asks="
          completed "$thread" "$current" completed ;;
      esac ;;
    '"turn/interrupt"')
      if [ -z "${top[threadId]}" ] || [ -z "${top[turnId]}" ]; then
        unexpected "turn/interrupt without a threadId or a turnId"
        [ -z "$id" ] || refuse "$id"
        continue
      fi
      answer "$id" '{}'
      completed "${top[threadId]}" "${top[turnId]}" interrupted ;;
    '')
      # An answer to one of the stand-in's own requests: the turn that asked completes. Its number
      # is one the stand-in wrote: no leading zero, and short enough for the shell's integers.
      n=${id#\"lab-ask-}
      n=${n%\"}
      if [ -z "$id" ]; then
        unexpected "a line with neither a method nor an id"
      elif [ "$n" = "$id" ] || ! [[ $n =~ ^[1-9][0-9]{0,8}$ ]] || [ "$n" -gt "$asks" ]; then
        unexpected "an answer to $(named "$id"), which the stand-in never asked"
      elif eval "[ -z \"\$ask_open_$n\" ]"; then
        unexpected "a second answer to $(named "$id")"
      elif [ -z "$result" ]; then
        unexpected "an answer to $(named "$id") without a result"
      else
        printf '{"id":%s,"result":%s}\n' "$id" "$result" >>"$log"
        eval "thread=\$ask_thread_$n; current=\$ask_turn_$n; ask_open_$n="
        completed "$thread" "$current" completed
      fi ;;
    *)
      unexpected "an unknown method $(named "$method")"
      [ -z "$id" ] || refuse "$id" ;;
  esac
done

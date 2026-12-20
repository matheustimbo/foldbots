#!/bin/sh
# A stand-in for the Codex app server, of the lab's own making. T3 Code starts it as the
# `codex` binary of one provider instance. It calls no model and opens no connection: it reads
# T3 Code's JSON-RPC lines on stdin, writes canned answers on stdout, and runs only the shell and
# the lab's tools. It notes in `received.jsonl` beside it the method of every line it reads, and
# the whole of each answer to one of its own asks. It writes no other part of a line: T3 Code's
# `thread/start` carries a bearer token for T3 Code's MCP server, which the stand-in only notes
# came (`"credential":true`).
#
# A turn whose text holds `lab-ask:<kind>` makes it ask T3 Code one request of that kind and wait.
# When T3 Code answers, the turn completes. Kinds: command, file-change, question.
here=$(dirname "$0")
log="$here/received.jsonl"

for arg; do
  case "$arg" in
    --version) echo "codex-cli 0.179.0"; exit 0 ;;
    app-server) mode=serve ;;
  esac
done
if [ "${mode:-}" != serve ]; then
  printf 'unexpected arguments: %s\n' "$*" >>"$here/unexpected.log"
  exit 2
fi

send() { printf '%s\n' "$1"; }
answer() { send "{\"id\":$1,\"result\":$2}"; }
refuse() { send "{\"id\":$1,\"error\":{\"code\":-32601,\"message\":\"not supported by the lab stand-in\"}}"; }
# The first string value of a key in a line, or nothing.
field() { printf '%s' "$2" | grep -o "\"$1\":\"[^\"]*\"" | head -n 1 | sed "s/^\"$1\":\"//; s/\"\$//"; }
turn() { printf '{"id":"%s","items":[],"status":"%s"}' "$1" "$2"; }

threads=0
turns=0
asks=0
while IFS= read -r line; do
  method=$(field method "$line")
  id=$(printf '%s' "$line" | grep -o '"id":\("[^"]*"\|[0-9]*\)' | head -n 1 | sed 's/^"id"://')
  if [ -n "$method" ]; then
    credential=
    case "$line" in *'"Authorization"'*) credential=',"credential":true' ;; esac
    printf '{"method":"%s"%s}\n' "$(printf '%s' "$method" | tr -cd 'A-Za-z0-9/_.-')" "$credential" >>"$log"
  else
    case "$id" in '"lab-ask-'*) printf '%s\n' "$line" >>"$log" ;; esac
  fi
  case "$method" in
    initialize)
      answer "$id" "{\"codexHome\":\"$here/home\",\"platformFamily\":\"unix\",\"platformOs\":\"linux\",\"userAgent\":\"codex_cli_rs/0.179.0 (lab stand-in)\"}" ;;
    account/read) answer "$id" '{"account":null,"requiresOpenaiAuth":false}' ;;
    model/list) answer "$id" '{"data":[]}' ;;
    config/read) answer "$id" '{"config":{},"origins":{}}' ;;
    skills/list) answer "$id" '{"data":[]}' ;;
    thread/start)
      threads=$((threads + 1))
      answer "$id" "{\"approvalPolicy\":\"on-request\",\"approvalsReviewer\":\"user\",\"cwd\":\"$here\",\"model\":\"lab\",\"modelProvider\":\"lab\",\"sandbox\":{\"type\":\"dangerFullAccess\"},\"thread\":{\"cliVersion\":\"0.179.0\",\"createdAt\":0,\"cwd\":\"$here\",\"ephemeral\":false,\"id\":\"lab-thread-$threads\",\"modelProvider\":\"lab\",\"preview\":\"\",\"projectId\":null,\"sessionId\":\"lab-session-$threads\",\"source\":\"appServer\",\"status\":{\"type\":\"idle\"},\"turns\":[],\"updatedAt\":0}}" ;;
    turn/start)
      turns=$((turns + 1))
      thread=$(field threadId "$line")
      current="lab-turn-$turns"
      answer "$id" "{\"turn\":$(turn "$current" inProgress)}"
      send "{\"method\":\"turn/started\",\"params\":{\"threadId\":\"$thread\",\"turn\":$(turn "$current" inProgress)}}"
      kind=$(printf '%s' "$line" | grep -o 'lab-ask:[a-z-]*' | head -n 1 | sed 's/^lab-ask://')
      asks=$((asks + 1))
      eval "ask_thread_$asks=\$thread; ask_turn_$asks=\$current"
      common="\"threadId\":\"$thread\",\"turnId\":\"$current\",\"itemId\":\"lab-item-$asks\""
      case "$kind" in
        command)
          send "{\"id\":\"lab-ask-$asks\",\"method\":\"item/commandExecution/requestApproval\",\"params\":{$common,\"startedAtMs\":0,\"command\":\"printf lab\",\"cwd\":\"$here\",\"reason\":\"The lab asks to run a command.\"}}" ;;
        file-change)
          send "{\"id\":\"lab-ask-$asks\",\"method\":\"item/fileChange/requestApproval\",\"params\":{$common,\"startedAtMs\":0,\"reason\":\"The lab asks to change a file.\"}}" ;;
        question)
          send "{\"id\":\"lab-ask-$asks\",\"method\":\"item/tool/requestUserInput\",\"params\":{$common,\"isBlocking\":true,\"questions\":[{\"id\":\"color\",\"header\":\"Color\",\"question\":\"Which color does the lab paint?\",\"options\":[{\"label\":\"Red\",\"description\":\"Paint it red.\"},{\"label\":\"Blue\",\"description\":\"Paint it blue.\"}]}]}}" ;;
        *)
          send "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$thread\",\"turn\":$(turn "$current" completed)}}" ;;
      esac ;;
    turn/interrupt)
      answer "$id" '{}'
      thread=$(field threadId "$line")
      send "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$thread\",\"turn\":$(turn "$(field turnId "$line")" interrupted)}}" ;;
    "")
      # An answer to one of the stand-in's own requests: the turn that asked completes.
      case "$id" in
        '"lab-ask-'*)
          n=$(printf '%s' "$id" | tr -dc '0-9')
          eval "thread=\$ask_thread_$n; current=\$ask_turn_$n"
          send "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$thread\",\"turn\":$(turn "$current" completed)}}" ;;
      esac ;;
    *) [ -z "$id" ] || refuse "$id" ;;
  esac
done

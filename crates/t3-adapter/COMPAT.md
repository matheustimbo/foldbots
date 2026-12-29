# T3 Code compatibility

The contract suite (`mise run contract`) passes against these versions. CI runs it against the
stable release on `main` and on every pull request that can reach it (the `adapter-contract` job). The nightly
row is checked only by a local run, with the AppImage installed as `t3`.

| Version | Build | Database migration | Orchestration protocol |
|---|---|---|---|
| 0.1.17 | stable release, Linux x64 tarball | 164 | 2 |
| 0.1.16-nightly.20261208.5927 | nightly desktop AppImage, run through its `t3` wrapper | 133 | 2 |

Confined bots run on 0.1.17 alone in the suite, so it is the one version the node takes for
tested (`TESTED_VERSIONS` in `src/engine.rs`). On any other the bots run and the node prints a
warning at start. With an orchestration protocol other than 2 no bot runs.

## Differences

No field the adapter reads differs between these versions, so the adapter needs no
per-version code.

Differences seen in answers the adapter does not read:

| Where | 0.1.17 | 0.1.16-nightly.20261208.5927 |
|---|---|---|
| `server.getSettings` keys | has `autoUpdateProviders`, `backgroundCompactionEnabled`, `codexMcpToolApprovals`, `defaultSidebarRowLayout`, `defaultSidebarRowLayoutSetAt`, `disabledAgentMcpServers`, `dismissedMcpSignIns` | has `linkedEnvironmentsEnabled` |
| Message `nodeId` | `node:run:<random>` | `node:run:<encoded run id>:root` |
| Stream event `id` | `event:<uuid v7>` | `event:thread:<thread id>:command:<command id>:<uuid>` |

## Behavior both versions share

- A message sent with `t3 thread send` is stored with `createdBy: "agent"` and
  `creationSource: "mcp"`, and it starts a run. The CLI has no deferred mode.
- An attachment's id changes when the message is stored: the upload id starts with `pending-`.
- The server writes a stream's next chunk only after the client acks the one before (a latch per
  chunk in the RpcServer bundled with 0.1.17). A client that stops acking pauses the stream, and
  nothing is lost when it acks again.
- `{"_tag":"Interrupt","requestId":"<id>"}` ends a stream: the server answers an `Exit` for that
  id, sends no `Defect`, and the socket stays open.
- The server sends `{"_tag":"Defect","defect":…}` when it cannot handle a frame the client sent
  (read in the bundled RpcServer, not triggered by the suite).
- `freshContext` on `message.dispatch` is stored on the run the message prepares
  (`runs[].freshContext`, matched by `runs[].userMessageId`), not on the message.
- `thread.settle` sets the thread's `settledAt`.
- A token the server never issued is refused by the ticket endpoint with 401 or 403.
- `server.getConfig` lists every provider with `installed` and `status` (`ready`, `warning`,
  `error`, `disabled`). With no provider CLI in reach, `codex` and `claudeAgent` are `error` and
  the others `disabled`, all with `installed: false`.
- An unknown RPC tag fails with a `Die` cause, `Unknown request tag: <tag>`. The socket stays open.
- A read-only session's mutation fails with `EnvironmentAuthorizationError`, naming the missing
  `orchestration:operate` scope.
- `thread.settle` is refused while the thread has a run that has not ended. `thread.stop` first.
- At startup the server reads `PATH` from a login shell (`$SHELL -ilc <command>`) and starts the
  Codex app server it finds there. When `$SHELL` gives no `PATH`, it tries the user's shell from
  `/etc/passwd`, then `/bin/bash`, which read the real profile. When none gives a `PATH`, it adds
  `/home/linuxbrew/.linuxbrew/bin`, `/usr/local/bin`, and `$HOME/.local/bin` where they exist
  (`hydratePosixPath` in 0.1.17).
- The contract lab gives the server a `SHELL` stand-in that runs its last argument and reads no
  profile, and a `PATH` with no provider CLI. That can fail open, and closing it needs a mount
  namespace: inside `bwrap` the AppImage cannot mount itself, because the setuid `fusermount3`
  does not work in a user namespace. So the lab detects instead. After each start it reads
  `server.getConfig` until every provider has settled and fails on any `installed: true`, and a
  watcher fails the test on any lab process whose executable is not T3 Code's own, a shell, or
  one of the lab's tools. The guard has its own contract tests with `codex` stand-ins. A
  `codex` that answers and exits at once can run between two looks of the watcher, and T3 Code
  then reports it `installed: true` with `status: "error"`, which the status check catches.
- A pending request needs a provider that asks. The lab's scripted provider is a shell script,
  `tests/support/scripted_codex.sh`, that the lab writes into its own directory and sets as the
  `binaryPath` of one Codex provider instance, `codex_lab`. It speaks the Codex app server's
  JSON-RPC on stdin and stdout, calls no model, and opens no connection. Both versions accept it
  when it reports version `0.179.0` (0.130.0 is reported `broken`, recommended `>=0.159.0`). The
  guard allows that one instance to be `installed: true` and no other, and the script uses only
  the shell and the lab's tools, so the process watch still fails on anything else it would start.
  The lab checks provider status again once `codex_lab` is in the settings and T3 Code has
  checked it, so the guard judges a list that holds it.
  `the_lab_sees_a_scripted_provider_that_runs_another_program` and
  `a_scripted_lab_still_sees_a_provider_t3_code_finds_on_its_own` show the guard still fires; the
  second reads that later check, and fails if the guard ignores the instance id or never allows
  the scripted instance.
- Besides the calls the scripted provider answers, both versions send it
  `configRequirements/read`, `thread/name/set`, and `thread/sample`. It refuses them, as the
  Codex app server refuses a method it does not have, and T3 Code goes on. It reads only a line's
  own `method`, `id`, `params`, and `result`, reads past an empty key, and it names anything
  else it did not expect (an unknown method, an answer to an ask it never made, whatever its
  number, a `turn/interrupt` without its thread or turn, a line that is not one JSON object),
  which fails the test. (`the_scripted_provider_reads_only_a_lines_own_fields`,
  `the_scripted_provider_reads_a_line_with_an_empty_key`,
  `the_scripted_provider_names_an_interrupt_without_its_thread_or_turn`,
  `the_scripted_provider_names_an_answer_to_an_ask_number_it_never_used`,
  `a_scripted_lab_fails_when_its_provider_saw_the_unexpected`)
- T3 Code 0.1.17 hands a `claudeAgent` provider its own MCP server, `t3-code`, on standard input, in
  a `mcp_set_servers` control request after `initialize`, with the server's URL and an
  `Authorization` header, and nothing in `--mcp-config`
  (`the_channel_t3_code_hands_its_tool_servers_by_is_the_one_named`). It waits for the answer's
  `added`, `removed` and `errors` before it sends the turn, and goes on when all are empty.
- T3 Code 0.1.17 starts a bot's provider three times before its first turn runs, one after the
  other: `--version` and `initialize` with `get_usage` and `get_settings`, both in its own
  profile's folder, and then the turn, in the thread's project. The launcher's filter passes all
  of it and refuses nothing (`two_bots_run_at_once_on_the_real_engine_each_in_its_jail`).
- `server.refreshProviders` starts a provider with `--version`, and `initialize` when its answer
  is no longer remembered, both in T3 Code's profile's folder. With `cwd` it also sends `initialize`
  to one started in that folder. A `--version` that fails turns the provider's status to `error`; an
  `initialize` that fails in `cwd` leaves it `ready`. The same test asks both of each bot while its
  session is open: the first two are answered, the one in `cwd` is refused, and it stays `ready`.
- T3 Code makes a project's work trees at `<base>/worktrees/<project>/<tree>` (read in the 0.1.17
  server). The node lets a bot's project sit there and nowhere else in the base folder
  (`WORK_TREES` in `src/node.rs`); the confined test runs one bot in a work tree the lab makes
  there.
- T3 Code sends the Codex app server a bearer token for its own MCP server in `thread/start`, as
  an `Authorization` header. The scripted provider writes no part of it to disk: it notes only the
  method of each line it reads, that a line carried the header, and its own asks' answers.
  (`the_scripted_provider_keeps_no_credential`)
- The installed `t3` wrapper, written by the desktop app, exports
  `T3CODE_CLI_PATH=<real home>/.t3/bin/t3` whatever the environment says, so a lab server started
  through it carries that path. A reviewer read that the server only checks the path's metadata;
  the suite does not check it.
- The nightly's `t3` wrapper mounts the AppImage under `$TMPDIR/.mount_T3-Cod*` with two
  `--appimage-mount` helpers in their own session. After SIGKILL the mount and the helpers stay;
  `fusermount3 -uz` and SIGHUP to the helpers remove them.

## Pending requests

Both versions behave the same for every call below. The lab made each request with the scripted
Codex: kinds `command`, `file-change`, and `user_input`, each with a `live` response capability
and no `supportsFeedback`. What Claude Code's requests add is under "A turn of Claude Code".

### Reading

- `orchestration.getThreadProjection` with `fields: ["runtimeRequests", "turnItems"]` gives both
  halves of a request: the runtime request (`id`, `kind`, `status`, `responseCapability`,
  `createdAt`) and the turn item whose `requestId` names it, `approval_request` (`prompt`,
  `reason`, optional `options`) or `user_input_request` (`questions`). Only `status: "pending"`
  waits. (`requests_of_each_kind_are_read_while_they_wait`)
- Codex approvals come with no `options`. T3 Code's own client then offers `cancel`, `decline`,
  `acceptForSession`, and `accept`, and the adapter offers the same four. They are the client's
  default, not options Codex offered, and the adapter gives them only to the approval kinds it
  knows (`command`, `file-read`, `file-change`, `permission`, `mcp-elicitation`).
- An item whose `options` is an empty list gets no defaults: the web client and both mobile
  clients fall back with `??`, which keeps `[]`, so they show no answer at all
  (`ComposerPendingApprovalActions.tsx`, `PendingApprovalCard.tsx`, `RequestCards.tsx`, read in
  the source). The adapter does the same and refuses every decision for it with `NotOffered`.
  The owner can only stop the run. (unit tests: the lab's Codex approvals carry no `options`)
- T3 Code's client pairs a `user_input` request only with a `user_input_request` item, an
  approval only with an `approval_request` item, and skips `auth_refresh` and
  `dynamic_tool_call` (`threadRequests.ts`, read in the source). The adapter joins the same way.
  Any other kind, or an item of the wrong type, reads as `Ask::Unread`, which it does not answer.
  (unit tests)
- T3 Code's client takes the last item listed for a request (`findLast`). The adapter does too,
  and also requires the item's `nodeId` to match the record's when both carry one: the record's
  `nodeId` is required in the schema and the item's is nullable. On both binaries the lab's
  items join this way (the stream and read tests see an `Approval`, not `Ask::Unread`). Several
  items for one request, or an item on another node, are unit tests only. A record listed twice
  is read once, as the last one listed (unit tests only: the lab never saw one listed twice).
  The watch matches an item to a record the same way, by request id and node, when it keeps an
  item a snapshot leaves out and when it drops the items of a request that ended. (unit tests)
- An option's answer is its `value`, or its `label` when it has none, as in T3 Code's client.
- An `approval_request` item can also carry `fullAccessOverride`, `appName`, and `pushHooks`
  (branch, hook files, hook commands). For a push hook approval the prompt is one generic
  sentence and what the push runs is only in `pushHooks`. The adapter carries all three. They
  are read from the source (`orchestrationV2.ts`, `providerPolicy.ts`) and unit tests only: the
  lab's Codex approvals carry none of them.

### The stream

- The `orchestration.subscribeThread` snapshot holds `runtimeRequests` and `turnItems`. One
  request then shows as `turn-item.updated` (waiting), `runtime-request.updated` (`pending`),
  `runtime-request.updated` (`resolved`), and `turn-item.updated` (completed), in that order. An
  answer from another client ends the request on every reader's stream.
  (`the_stream_shows_a_request_arrive_and_go_away`)
- The snapshot names its thread in `projection.thread.id`, and every event in `event.threadId`.
  A turn item also names its own thread in `threadId`, which the schema requires
  (`orchestrationV2.ts`). The watch reads all three and refuses an item about another thread
  with `RequestWatchError::OtherThread`, changing nothing: another thread's snapshot, an event of
  any type that names another thread, and a snapshot or event whose request turn item names
  another thread. A request or turn item event without `threadId`, and a request turn item
  without its own, fail to decode; an event of another type without one is taken. On both
  binaries, another thread's snapshot is refused this way
  (`the_stream_shows_a_request_arrive_and_go_away`); the rest is unit tests.
  `GetPendingRequests` joins no item that names another thread than the projection's: the
  request reads as `Ask::Unread`. (unit tests)
- The same snapshot applied again raises nothing (both binaries). A later snapshot that leaves out
  the item of a request it still lists as pending keeps the item the watch already has, so the
  request does not turn into `Ask::Unread` (unit tests only: the lab cannot make T3 Code leave
  an item out).
- The watch drops the records of requests that ended and their items, and turn items that ended
  before their record arrived. An open item whose record arrives already ended is dropped with
  it. An open item stays while no record it belongs to is held: one whose record never arrives,
  and one that arrives after its ended record was dropped. That one stays until it ends or the
  next snapshot. The watch keeps one entry per item id, so the leftover is one entry for each
  item T3 Code sends for that request: one per request in the lab, whose requests each have one
  item. (unit tests)
- A snapshot, or a request or turn item event, that does not decode is an error for that item;
  the subscription goes on and the watch keeps what it had. An unknown response capability or
  kind decodes and is kept as unknown. (unit tests)

### Answering

- The checks below guard against mistakes in the code that calls the adapter. They are not a
  security boundary against that code: a caller can decode a `PendingRequests` from JSON of its
  own, since every `Rpc::Response` and `StreamRpc::Item` implements `Deserialize`, and can send a
  command it wrote by hand through the public `Rpc` trait, as the contract tests do. Private
  fields stop the calling code from editing by mistake what T3 Code sent. T3 Code itself, and
  later the project's broker, are the boundaries.
- `runtime-request.respond` with `decision` reaches Codex as `{"decision": …}`. With
  `answers: {"color": "Blue"}` it reaches Codex as `{"answers": {"color": {"answers": ["Blue"]}}}`.
  (`an_approval_and_answers_reach_the_agent`)
- T3 Code does not check a decision against what the request offered. It takes `acceptAlways`,
  which its own client never offers, and passes Codex `acceptForSession`. The adapter therefore
  checks a decision or an answer against the request and refuses the rest with `AnswerError`,
  sending nothing. (`t3_code_passes_on_an_answer_the_request_did_not_offer`)
- A question takes the owner's own words unless it says `allowCustomAnswer: false`: T3 Code's
  client tests only `=== false` (`pendingUserInput.ts`), and the Codex question the lab raises
  carries no such field. The adapter reads it the same way, and the words reach Codex as
  `{"answers": {"color": {"answers": ["Green"]}}}`. (`an_approval_and_answers_reach_the_agent`)
  A question that says `false` is read from the source and unit tests only: neither the Codex nor
  the Claude adapter in T3 Code sets the field.
- `PendingRequest::answer` sends an answer only in a form T3 Code's own client would submit
  (`resolvePendingUserInputAnswer` in `pendingUserInput.ts`, read in the source), and refuses
  the rest before sending:
  - Own words are taken unless the question says `allowCustomAnswer: false` or is a multiple
    choice that requires options: `multiSelect: true`, `required: true`, and a `minSelections`.
    The client says "Text or attachments cannot stand in for a required minimum of checked
    options".
  - A multiple choice is always sent as a list, each option once, in the order first given. One
    `Answer::Choice` is a list of one. An empty list ("none of these") is taken unless the
    question says `required: true`; the server reads it as "None selected" on the message path.
    Codex and Claude do not set `required`, so an empty list answers their multiple choices. A
    list that is not empty names at least `minSelections` different options, or one.
  - A single choice takes one option, never a list.
  - A question left out is taken only when it says `required: false`.
  - Blank own words are refused, with one exception. For a question marked `required: false`
    with no options, the client submits `""` when the owner gives no words, whether or not the
    question takes own words, and the adapter takes blank words there and sends `""`. On the
    message path the server reads `""` and a question left out the same way, as skipped. On the
    live path they differ: Codex is passed `{"answers": [""]}` for `""` and nothing for a
    question left out. Sending what the client sends keeps the agent seeing what it sees from
    T3 Code's own client. Leaving the question out is taken too.
  - Own words are sent without the blanks around them. An option with no `value` is picked and
    sent by its label without the blanks around it, and one whose label is blank cannot be
    picked. An option's `value` stays exact. (`own_words_and_a_label_are_sent_trimmed`)
  - Blank decline feedback is refused. The server refuses it on the respond path with the same
    words as feedback the request does not take (read in the source).
  Where the adapter still differs from that client:
  - Blank own words on a multiple choice that takes "none of these" are refused. The client
    sends `[]` there. `Answer::Choices(vec![])` gives the same answer.
  - A multiple choice left out of the answers, when it is marked `required: false`, is sent as
    no entry. The client sends `[]`, or `""` when the question has no options. On the message
    path the server reads `[]` as "None selected" and the other two as skipped.
  - `initialAnswer` (a prefilled answer, whose blanks the client keeps) is not read.
  - An answer that is only attachments cannot be given.
  On a `live` request the server checks none of the other rules above about the answers, only
  that each answer names a question. On a `message` request it also refuses, with "Answer each
  question before sending.", a question not marked `required: false` whose answer is missing,
  blank, or an empty list where "none of these" is not taken (`Orchestrator.ts`, read in the
  source).
  `required`, `minSelections`, `multiSelect`, the empty-list answer, the trimming, and what
  Codex is passed for `""` against a question left out are read from the source and unit tests
  only: the lab's Codex question sets none of them.
- `thread.user-input.dismiss` is taken only for a `user_input` request whose response capability
  is `message`, which T3 Code then answers with `cancel` (read in the source, not exercised).
  `PendingRequest::dismiss` refuses the rest before sending: questions the run waits on
  (`NotDismissible`), an approval, and a request it does not read (`WrongAsk`).

### Refusals

Every refusal is a `Fail` cause whose error is `OrchestrationV2DispatchCommandError`, with the
command in `commandType` and the reason in `detail`. `RequestRefusal::read` maps them as below
and reads nothing else: a refusal of any other command reads as none, a missing thread included. (`a_refused_answer_says_why_as_far_as_t3_code_tells`)

| Case | `detail` | `RequestRefusal` |
|---|---|---|
| Respond with an id the thread never had | `Runtime request <id> was not found.` | `NotFound` |
| Respond with an id from another thread | the same | `NotFound` |
| Respond or dismiss on a thread that does not exist | `No orchestration projection exists for thread <id>.`, cause `ProjectionStoreThreadNotFoundError` | `ThreadNotFound` |
| Respond to a request already answered, here by another client | `Runtime request <id> is resolved.` | `Ended(Resolved)`; `expired` and `cancelled` read the same way (unit tests only), and any other word, `pending` included, reads as none |
| Respond with feedback to Codex | `Feedback requires a live approval that supports it and a decline decision.` | `FeedbackNotTaken` |
| Dismiss a question the run waits on, sent by hand | `This question needs an answer. Answer it or stop the turn.` | `NeedsAnswer`; the adapter refuses it first with `NotDismissible` |
| Dismiss an answered question, or an id the thread never had | `This question has already been answered.` | `NotWaiting` |
| Respond with an answer keyed by no question | `No question has the id "<key>". Key each answer by a question id.` | none; the adapter refuses it first with `UnknownQuestion` |
| Respond or dismiss under a command id that was refused before | `Command <id> was previously rejected: <the first reason>` | `RefusedBefore` |
| Respond to a `not_resumable` request | the request's own reason (read in the source) | none; the adapter refuses it first with `AnswerError::NotResumable` |

T3 Code looks a request up by thread and id together, so an id from another thread cannot be told
apart from one it never made.

### Unproven

- Kinds `permission`, `dynamic_tool_call`, and `auth_refresh`, and any provider other than Codex
  and Claude Code.
- A question T3 Code's own MCP tool asks. The scripted providers cannot call it without a
  connection.
- A request that waits as `not_resumable`. Unit tests cover how the adapter reads it.
- Questions with `allowCustomAnswer: false`. Unit tests only.
- Long threads. The snapshot can leave older turn items out (`hasMoreHistory`,
  `turnItemsOmitLocalVisible`). A watch keeps an item it already has, but a reader whose first
  snapshot leaves a pending request's item out reads it as `Ask::Unread` until the item arrives.
  Whether `getThreadProjection` bounds `turnItems` is not checked, and reading them loads every
  turn item of the thread.
- Whether a request id can repeat within a thread, and whether a pending request's item can
  change what it asks under the same item id. The adapter keeps one record per request id, the
  last it saw, and one item per item id, the last it saw, also when one snapshot lists either
  twice; a change to either raises the request again with what it now asks. (unit tests)

## A turn of Claude Code

Checked against stable 0.1.17 (`contract/turn.rs`, `contract/reader.rs`), with a second stand-in,
`tests/support/scripted_claude.sh`, as the `claude` binary of one provider instance. It speaks
Claude Code's stream-json lines, calls no model, and opens no connection. What T3 Code does with
those lines is proven. That the real Claude Code sends them in the same cases is not: the shape of
each line comes from T3 Code's source and from recordings of the real one, which hold only the
mode `default` and the tool Bash.

### The run and its text

- A run's `userMessageId` names the message that started it. It is told as `starting`, `running`,
  and then how it ended, and one status can be told twice. It stays `running` while an approval or
  a question waits: whether the bot waits is read from `TurnWatch::pending`, never from the run.
  (`a_run_says_running_while_a_request_waits`)
- `message.updated` carries the whole text so far each time, with `streaming: true` while it grows.
  The text grows by paragraphs, and one that has not ended is held back for a moment: after a pause
  (800 ms, read in the source) T3 Code sends it as it is.
  (`a_message_grows_and_the_next_one_waits_for_the_turn_to_end`,
  `a_message_that_stopped_growing_can_be_cut_short`)
- `streaming: false` says that the text grows no more, and not that it is whole. When a stop, an
  error, the end of the provider, or a restart cuts the turn, the half message comes with
  `streaming: false`, and live that is before the run says how it ended. A message is over only
  when its run is, and the run's status says whether it was cut.
  (`a_message_that_stopped_growing_can_be_cut_short`)
- A message sent with `start_immediately` while a turn runs is `queued`, and starts when that turn
  has ended (the same test).
- A turn that fails gives a turn item `error` with status `failed`, whose `failure` has a class and
  a message, and then the run as `failed`. (`a_turn_that_fails_says_why`)
- An `error` item with another status is no failure of the turn. While Claude Code tries a call to
  its model again, T3 Code shows an `error` that is `running`, and `completed` once the call worked.
  The adapter reads only a `failed` one as a `Failure`. (`a_retry_that_recovers_is_no_failure`)
- One `error` that is `failed` is not about the run: "Answer delivery not confirmed", which T3 Code
  adds when it took an answer and could not hand it to the provider. The adapter tells it by the
  start of the item's id, as `TurnChange::AnswerUnconfirmed`. (read in the source, unit test)
- A failure's message can name T3 Code or the provider, as "Claude Code process exited with code 3."
  does. It must not be passed as it is to a crate that names neither.
- `thread.stop` ends the run as `interrupted` and a question it waited on as `cancelled`. The next
  message is answered. (`a_stop_ends_the_turn_and_the_question_it_waits_on`)

### What a request shows

The record comes before the item that says what is asked, so a request can read as `Ask::Unread`
for a moment. The tool's own item comes before both. The record's `nativeRequestRef` and the tool
item's `nativeItemRef` hold one id, the provider's for that use of the tool, and
`TurnWatch::tool_of` joins them. (`each_tool_waits_with_what_t3_code_knows_of_it`)

| Tool | `kind` | The request's own text | The tool's item while it waits |
|---|---|---|---|
| `Bash` | `command` | The exact command | `command_execution`, the first command heard, without the blanks around it |
| `Edit`, `Write` | `file-change` | Not what runs | `file_change`, the whole path. No content and no count of lines |
| `Read` | `file-read` | Not what runs | `dynamic_tool`, the name and the input |
| `WebFetch`, `WebSearch` | `command` | Not what runs | `web_search`, the address or the words in `patterns` |
| A tool of an MCP server | `command` | Its input's `command` when it has one, and else not what runs | `dynamic_tool`, the name and the input |
| `Agent` | `command` | Not what runs | None |
| An MCP server's own form | `mcp-elicitation` | The server's message, its name in `appName` | None |
| `AskUserQuestion` | `user_input` | The questions | Not read |

- Every approval of a tool is `live` with `supportsFeedback: true`. A question and an MCP server's
  form take no feedback.
- T3 Code shows an input's `command` as the request's text for any tool, so a text that reads as a
  command does not make the request one of `Bash`. The tool's item tells them apart.
- The tool's item keeps the first input T3 Code heard. When the request then names another command,
  as after a hook changed it, the item still shows the first, and the request's text is what runs.
  `Tool::is_command` tells the two apart.
  (`a_request_can_name_another_command_than_the_tools_item`)
- The same holds for a path, a web address, and the input of any other tool: the item shows what the
  bot first said, and the provider does what the request says. The adapter does not read the
  request's own input, so there is nothing to compare with, and what these items show is a claim.
  (`what_a_tool_shows_is_a_claim`)
- The wait for what a request asks is for its own item, while it reads as `Ask::Unread`. That
  `tool_of` gives nothing is no reason to wait or to refuse.

### What an answer does

- The usual answers are `cancel`, `decline`, `acceptForSession`, and `accept`. A request that says
  `suppress_always_allow_rule` offers `decline` and `accept` alone, so `cancel` is not always there.
  (`each_answer_reaches_the_provider_as_t3_code_words_it`)
- `acceptForSession` passes on every permission Claude Code suggested, for the session. That can be
  a narrow rule, and it can be the mode `acceptEdits`, which frees every edit. With no suggestion
  T3 Code adds a rule for the tool's name alone, which frees the whole tool.
- `decline` with feedback denies with the words at the end of the message. `cancel` denies with
  `interrupt: true`, and the run ends as the provider then says, `interrupted` for a real cut.
- An answer under a command id T3 Code already took gets the same receipt, from another client too,
  and the provider hears it once. (`an_answer_sent_twice_under_one_id_is_one_answer`)
- T3 Code looks only at the id, also after a restart. (`a_command_id_keeps_its_first_outcome`)
  - Another decision under the same id succeeds, and only the first one counts.
  - An answer to another request of the thread under the same id succeeds, and that request goes on
    waiting.
  - An id that was refused once is refused for ever, a good answer under it too:
    `Command <id> was previously rejected: <the first reason>`, `RequestRefusal::RefusedBefore`.
- That the call succeeded does not say that this answer counted. The `answer` of
  `RequestChange::Ended` says which answer T3 Code took. Neither says that the provider heard it:
  the request ends first, and T3 Code hands the answer over after.
  (`a_request_ends_before_the_provider_hears_the_answer`)
- T3 Code takes `answers` of any shape, also on an approval. The adapter drops what is not text.
  (`answers_out_of_shape_leave_the_thread_readable`)
- Answers to questions reach Claude Code by each question's whole text, several joined by `, `.
  (`a_question_waits_and_its_answers_reach_the_provider`)
- A request Claude Code takes back ends as `cancelled` with no answer.
  (`a_request_the_provider_takes_back_ends_unanswered`)

### The mode of a thread

`thread.create` sets it as `runtimeMode` and `thread.runtime-mode.set` changes it. The next turn
starts Claude Code in it. (`each_mode_starts_the_provider_in_its_own`)

**`full-access` frees every command, also outside the project's folder.** T3 Code and Claude Code
hold back nothing there but what is listed below. The confinement the bot runs in is the only wall.

| `runtimeMode` | `--permission-mode` |
|---|---|
| `full-access` | `bypassPermissions`, with `--allow-dangerously-skip-permissions` |
| `auto` | `auto` |
| `auto-accept-edits` | `acceptEdits` |
| `approval-required` | `default` |

- Each comes with `--permission-prompt-tool stdio`, so Claude Code can ask in every mode, and T3
  Code raises whatever it asks. In `full-access` such an approval carries `fullAccessOverride`.
- T3 Code itself refuses two things, and the owner never hears of them:
  - In `full-access`, a Bash request whose reason names a dangerous removal. In `auto-accept-edits`
    it asks. (`a_dangerous_removal_is_refused_unasked_in_full_access_alone`)
  - In every mode tried, `full-access` and `approval-required`, `ExitPlanMode`: the bot is told to
    stop and wait for the owner. T3 Code keeps the plan as an item of its own, which the adapter does
    not read. (`a_plan_is_refused_unasked`)
- `thread.runtime-mode.set` is refused while a turn runs. The mode stays with the thread for all
  later turns, and making the thread again does not change it: under the same command id T3 Code
  answers with the first receipt, and under another it refuses.
  (`a_mode_stays_through_a_running_turn_and_a_repeated_create`) `foldbots-server` sets it as soon as
  it sees another than the owner's file says and no turn runs, and looks again before each message. A
  turn that runs in a mode in which a bot of `asksFirst` does not ask is interrupted.
  (`a_bot_that_is_to_ask_first_does_so_before_the_owner_writes`)

### A new subscription

(`a_new_subscription_tells_it_all_again_but_for_ended_requests`)

- Each subscription begins with a snapshot, and `TurnWatch` then tells every run, message, tool, and
  failure in it again, also to a watch that told them before. A reader tells them apart by their
  ids, and must not count them twice.
- Only a watch that knew a request tells its end. A new watch, as after the reader's own restart,
  tells nothing of one that ended meanwhile. That reader compares what it held as waiting with
  `TurnWatch::pending` after the snapshot.

### A restart of T3 Code

(`a_restart_ends_a_waiting_approval_and_keeps_a_question`,
`a_crash_expires_a_waiting_approval_and_keeps_a_question`,
`a_setting_decides_whether_a_cut_turn_goes_on`)

- A waiting approval is over: `cancelled` when T3 Code was told to stop, `expired` when it was
  killed, with no answer either way. A late answer is refused as ended. Its run is `cancelled` and
  does not go on.
- A waiting question stays `pending` under the same id, and its response capability becomes
  `message`. Its answers begin a new run, whose message T3 Code writes as the owner's: `createdBy`
  is `user` and `creationSource` is `server`, and no client sent it. The question can also be
  dismissed, which ends it as `resolved` with the decision `cancel`.
- Any other turn that was cut goes on by itself in a new run, whose `restartContinuationOfRunId`
  names the cut one, while the setting `continueThreadsAfterServerUpdate` is on. It is on by
  default. A turn the provider had not begun does not go on (read in the source).
- A message that was queued stays `queued` with `queueHeld: true`, whatever that setting says, and
  also once the turn that went on has ended. The owner's next message lets it go. With no turn under
  way that message is answered first, and the held one after it. While the cut turn goes on it is
  queued behind the held one, which is then answered first.
  (`a_conversation_goes_on_after_t3_code_was_killed`, and read in the source)
- T3 Code resumes Claude Code's session only when it finds the session's transcript in the
  provider's home. The stand-in keeps none, so T3 Code began a new session and wrote the old
  conversation into its first prompt.

### What tasks stand on

(`contract/steps.rs`)

- A tool of our own server comes in the stream as a `dynamic_tool` while it still runs, with its whole input:
  T3 Code makes the item from Claude Code's finished message, and not from the pieces that are streamed before
  it. A title and twelve steps of 120 characters each stay under the 16,384 bytes where T3 Code cuts, also in
  characters of four bytes. A call that the server answered with an error is `failed`.
  (`the_steps_of_a_task_come_whole_and_unasked`)
- T3 Code raises no request for such a tool by itself, also in `approval-required`: it asks only when Claude Code
  does. The launcher's `--allowedTools=mcp__foldbots__*` is what keeps Claude Code from asking. Not checked with
  the real Claude Code.
- `queue.resume` lets go on what T3 Code held after its own restart or crash, as after a `thread.stop`. The turn
  keeps its id. (`what_a_restart_held_goes_on_once_the_queue_is_resumed`)
- A turn that met the usage limit fails with the class `usage_limit`. T3 Code goes on after the limit by itself
  only with its setting `autoResumeLimitedThreads`, which is **off** at first.
  (`a_usage_limit_is_told_and_nothing_goes_on_after_it_by_itself`)
- With that setting on, the turn that goes on is a new run whose `usageLimitContinuationOfRunId` names the one that
  met the limit, with a message of T3 Code's own. Before that the thread says so in `limitRecovery`: the run, when
  the limit is over, and `autoResume`. T3 Code goes on only with the last run of a thread, and only when it knows
  when the limit is over (read in the source). The connector says meanwhile that the turn waits for the limit, and
  then that the same turn went on, so the service sends no try of its own beside it. (`a_turn_that_t3_code_takes_up_after_the_limit_is_one_turn`)
- `thread.metadata.update` with `limitRecovery: { runId, resetAt, autoResume: false }` keeps T3 Code from going on
  with that run, also before it planned to: it plans nothing for a run and a reset time that the thread already
  names. `limitRecovery: null` only takes a plan away, and T3 Code can make another. It refuses the command for any
  run but the last, and for another time than the failure's `resetAt`, and it makes no plan by itself in those cases
  either. `thread.stop` does the same, and holds what waits. `queue.resume` is then refused for as long as the turn
  that met the limit is the last one, so the connector stops the thread only where the bot leaves the channel. (all
  of it read in the source, and `what_was_stopped_or_left_at_the_limit_does_not_go_on`)
- Behind a turn that met the usage limit nothing that waits goes on, and T3 Code does not say so: the turns stay
  `queued` without `queueHeld`. Only `thread.stop` or a restart of T3 Code gives them that mark. In both states the
  owner's next message lets them go on, and is answered first. A turn by which T3 Code goes on by itself takes the mark
  from none (read in the source). So the connector shows a bot at the limit as at rest while something waits without the
  mark, lets what the owner writes in another of its channels go, and tells what has it as held only once another turn
  began. What was asked for after the limit was met can be the turn that lets the others go on, so by `requestedAt` that
  counts as work.
  (`what_waits_behind_the_usage_limit_is_answered_once`,
  `a_bot_at_the_usage_limit_in_one_channel_answers_in_another`)
- `queue.resume` is refused there, in both states: `Continue the limited thread before resuming its queue.` The
  connector takes that as an answer, by the words or by the bot's last turn. It asks no second time, or what the owner
  writes next would wait behind that. (same test)
- `thread.stop` after a restart keeps T3 Code from going on with the turn that the restart cut: it looks for a stop
  of that run before it goes on, and once more as it begins the new one. (read in the source)
- After a crash, a turn that ran goes on in a new run, one that waited is held, and one whose permission was open is
  `cancelled` and does not go on. The connector tells them as completed, held and cut, one end each, and has the
  last go on with a message of its own. (`a_crash_of_t3_code_in_a_turn_leaves_each_task_one_end`,
  `a_crash_with_a_permission_open_takes_a_new_try`)
- With the service that keeps tasks (`contract/joined.rs`): of a kill of the node service, of the central service and
  of T3 Code in one turn, only the last cuts it, and T3 Code goes on with it in one new run, beside which the service
  sends no try (`a_task_outlives_a_kill_of_each_program`). After the usage limit one run follows, T3 Code's or the
  service's (`a_task_at_the_usage_limit_goes_on_once`). A bot that moves leaves its thread, and the new one has one
  run for the turn that was at work and one for the message that waited behind it
  (`a_bot_that_moves_takes_its_task_and_what_waits_along`).

## The broker's engine

Checked against stable 0.1.17 only (`engine_contract` in `tests/contract.rs`).

- The first item of `orchestration.subscribeShell` is `{ kind: "snapshot", snapshot }`, whose `projects` and
  `threads` are those of the whole server, each thread with its `id`, `projectId` and `title`. A thread that
  is archived is not among them. An interrupt ends the stream with its `Exit`.
  (`a_listing_has_the_shape_the_engine_reads`; the archived ones are read in the source)
- `displayName` of a provider instance is only shown. A change of it through `providerInstanceMutation`
  leaves a turn that runs on the instance alone.
  (`who_takes_the_central_services_place_reaches_the_bot_alone`)
- `orchestration.getThreadProjection` with `fields: []` answers the thread's summary, its
  `projectId` among it, and every list field empty, `messages` too. An unknown field name fails
  with a `Die` cause listing the known ones. (`locating_answers_the_project_and_no_message`)
- For a thread it does not have, with any `fields` and any id text, it fails with one `Fail`
  cause: `OrchestrationV2GetThreadProjectionError`, caused by `OrchestratorProjectionError`,
  caused by `ProjectionStoreThreadNotFoundError`. (`a_missing_thread_is_not_found`)
- A launch's `thread.create` and `message.dispatch` with `start_immediately` both succeed in a
  lab with no provider; the thread holds the prompt as its user message. The run it starts has
  no provider binary to run, so nothing past the stored message is checked.
  (`a_launch_creates_the_thread_and_its_first_message`)

## The central service's engine

What `foldbots-server` relies on, checked against stable 0.1.17 only, with a confined stand-in for
Claude Code (`talk` in `tests/contract.rs`).

- `foldbots-server` holds no session. All it says goes through the gate of `foldbots-node` (`src/gate.rs`), which
  speaks to T3 Code with the node's own and passes what is on a closed list. What that holds against, and what it does
  not, is at the top of that file.
- The node's session has `orchestration:read`, `orchestration:operate` and `providers:manage`. A change to
  provider instances, the owner's own too, needs no `settings:write`. Without that T3 Code refuses a change to any other
  setting. (`registering_a_bot_writes_its_instance_and_keeps_the_owners`)
- With `providers:manage` a message of just `/logout` signs the provider out (read
  in the source). The gate refuses that one.
- `GET /api/projects` lists every project with its folder as `workspaceRoot`. T3 Code takes one
  project for a folder, so the bot's thread goes into the one the owner made.
- `modelSelection` on `message.dispatch` picks the instance that answers, whatever the thread's own
  selection is.
- **A picture of the owner's reaches the model only as an attachment of the kind `image`.** T3 Code then gives Claude
  Code an image block beside the text. The same bytes as a `file` gave it none.
  (`the_provider_receives_the_owners_picture_as_an_image_block`, `a_picture_from_the_owner_reaches_the_bot_through_the_gate`)
- Claude Code's session ends after two idle minutes. The next message starts another process, and is
  answered. (`a_message_after_a_long_pause_is_answered`)
- A command T3 Code refuses for a reason that passes, such as `Active run … has no provider thread
  for queued dispatch`, is refused under its id for ever after (read in the source). So the
  connector sends it again under the next id of a chain, which it makes the same way each time.
- A provider that is under way does not end with `foldbots-node`. Its turn goes on, and fails only
  if it needs the model, whose way out the node service holds. The suite's stand-in calls none.
  (`a_conversation_goes_on_after_the_node_service_was_killed`)
- A thread that was deleted cannot be read, like one that never was. Both fail with
  `ProjectionStoreThreadNotFoundError`, which is the error's own cause for a deleted thread and the
  cause of that cause for the other. Its `thread.create` is still answered with the first receipt,
  and makes nothing. The connector then goes on in the next thread of a chain. Deleting the project
  deletes its threads. (`a_bot_whose_thread_was_deleted_goes_on_in_another`)
- A command id belongs to the thread it was first used in. In that thread the same id is answered with
  the first receipt and does nothing. For another it is refused with `Command … was already handled for
  thread … and cannot be replayed for ….`, also once the first thread was deleted. The connector makes
  the id of a message from the owner's message, so that answer means that T3 Code took the message in
  a thread that is gone. Whether the bot ever got it, or it only waited there, the answer does not say.
  The connector tells the owner so and goes on with the next message.
  That holds for another command under the id too, and for a thread that never was. So the connector asks, once a
  thread is gone, which of the turns whose end nobody heard were in it. An id that T3 Code did not have is refused
  for good by that, and the message then goes under the next of its chain.
  (`a_command_id_is_of_the_thread_it_was_used_in`,
  `a_message_t3_code_took_in_a_deleted_thread_stops_no_other`)

### What ends a turn

(`an_interrupt_ends_one_turn_and_a_stop_holds_what_waits`)

| | `run.interrupt` with the turn's id | `thread.stop` | `queued-run.cancel` with the turn's id |
|---|---|---|---|
| A turn that runs | ends as `interrupted` | whichever runs ends as `interrupted` | not for this |
| A turn that waits | refused: `Run … is not interruptible.` | stays, with `queueHeld: true` | ends as `cancelled`, without a `startedAt` |
| A turn that is over, with something in the background, and no other began since | what is in the background ends | the same (read in the source) | not for this |
| A turn that is over, with nothing there | refused, as above | taken, and does nothing (read in the source) | not for this |
| A turn that has no `startedAt` yet | ends as `interrupted`, still without one | not checked | not for this |
| Messages that wait behind it | go on by themselves | are held until the owner writes another, or `queue.resume` | go on |

The connector ends one turn with `run.interrupt`, the bot's own too, and takes a waiting one back
with `queued-run.cancel`. A `thread.stop` would also end a turn that began between the look and the
command, and hold a message of the owner's. It is sent for a turn that comes without an id, which
0.1.17 was not seen to send, and for a bot that is paused or was removed, where all of that is wanted.
What T3 Code holds for any other reason is told on the terminal.

**A pause is a `thread.stop`, and its end a `queue.resume`.**
(`what_a_stop_held_goes_on_in_order_once_the_queue_is_resumed`,
`a_paused_bot_stops_in_its_turn_and_a_removed_one_for_good`) `queue.resume` clears every `queueHeld` of
the thread, and the messages begin one after the other in the order they came. A new message clears them
too, but T3 Code then answers that one first, so the connector sends `queue.resume` before the first
message that waited in the central service. T3 Code takes both commands where there is nothing to stop or
to let go on. It refuses `queue.resume` in a thread that is archived.

**A bot that goes to another folder begins again in new threads.**
(`a_bot_in_another_folder_knows_no_word_of_before`) The connector stops the old thread, sends the messages to
the new one that wait there or whose turn did not end well since the move was asked, takes back what waits,
and puts the old thread in the archive with `thread.archive`. The order matters: `queued-run.cancel` leaves the
turn as `cancelled`, and **its message is in the thread no more**. The `completedAt` of a turn tells what the
move cut from what was over before.
The node's gate lets `thread.archive` through only for a thread in which nothing goes on or waits
(`only_a_thread_that_is_over_goes_to_the_archive`), and on whatever instance it is: the owner may have picked one
of their own there. The bot's instance has one id in all of its folders, so the gate's check of it holds for the
threads of each.

**A turn that fails because its instance went holds what waits behind it, with no `thread.stop`.**
(`what_waited_is_answered_after_a_removal_that_came_to_nothing`) The node service stops a bot and takes
its instance away. The turn under way ends as `failed`, and up to two seconds later every message behind
it has `queueHeld: true`. Once the instance is there again, `queue.resume` lets them go on, in order. Not
checked: a turn that ends well in the moment before its instance goes, so that the next begins on none.

An interrupt lets what waits begin at once, so the connector takes back every turn that waits for
another instance before it interrupts one. When T3 Code gives no answer to that which can be read, the
connector interrupts all the same: the one that waited then begins, and is stopped too.

**A turn that was taken back counts as the last one** (read in the source). After that, T3 Code refuses
to interrupt the turn before it once that one is over, also when it left something in the background.
The connector then tells that the turn ended before it could be stopped, and what is left there runs on
until someone stops it in T3 Code. It takes a turn elsewhere that is over, with something in the
background and another that waits behind it, which T3 Code lets begin by itself unless it is held.

T3 Code writes `startedAt` with the status `running`, before it gives the turn to the provider, and
gives it nothing of the conversation when the turn is no longer `starting` by then (read in the
source). A turn that ended without one gave its instance no word of the thread.
(`a_turn_that_never_began_gave_its_instance_nothing`) **It is not true that nothing happened there**:
T3 Code opens or resumes the session of that instance, in the folder and the mode of the thread, while
the turn is still `starting` (read in the source). Not verified: whether to open one runs anything from
the bot's folder, as a hook or a tool server that a file there names.

A refusal is for ever under its id, so each later try goes under the next of the chain.

### A bot in several channels

(`a_bot_in_two_channels_is_at_work_in_one_at_a_time`, `a_bot_removed_from_a_channel_hears_nothing_more`,
`a_skill_that_another_bot_names_does_not_run`)

- T3 Code keeps one session of Claude Code for each thread, and it stays open between turns. The launcher
  lets a bot have one session at a time, and refuses the second after 10 seconds. The turn of the second thread
  then ends as `failed`. (seen once by hand, with no detach between two threads of one bot)
- `orchestration.getThreadProjection` with `fields: ["runs", "providerSessions"]` gives the runs, and the
  sessions that are open for the thread, each with its `id` and `status`. A status of `ready` was seen, and
  the list is empty after a detach. Any other status than `stopped` is taken for an open one.
- `provider-session.detach` with `threadId` and `providerSessionId` ends that session, and what the provider left
  in the background with it. The session of `orchestration:operate` may send it. The turn of another thread
  begins right after it, and the next message in the first thread begins another session, which goes on with
  that conversation.
- The connector sends it only once no run of the thread is under way. A queued run with `queueHeld: true` is
  none: nothing works on it. Nor is one that waits behind a run that met the usage limit, which has no mark.
- `queued-run.cancel` takes a held run back too. After `thread.stop` the connector does so with each that waits in
  a channel the bot left, so that none of them begins when the bot comes to that channel again.
- T3 Code also starts Claude Code by itself, to ask what it can do. That is no session of a thread, and it does
  not wait for one that is open.
- **The detach is answered before the process is gone** (read in the source). The session leaves the list with the
  command, and T3 Code ends the process after that. Nothing it says tells when. A session that takes longer to
  die than the launcher waits makes the next turn, in the other thread, end as `failed`.
- **T3 Code opens links of its own wherever they stand in a message**, also on a line that begins with `>` (read
  in the source, and seen). `[Assistant quote](t3-citation://v1/…)` becomes a number, and what it cites goes to the
  end of the message, its `comment` as "a user-authored request". `[…](t3-context://v1/…)` becomes a reference
  with a block at the end. Both patterns take their letters as they are, with no space, no angle brackets and no
  reference link. `t3-thread:` links it finds in more forms, and in all of them by the scheme in one piece. So
  the connector puts U+2060 in every `t3-…:` that is not the owner's own word to the bot, as T3 Code itself does
  with `t3-context:` and `@` in what a webhook sent.
- **T3 Code runs a skill that is named anywhere in a message to Claude Code**
  (`a_skill_that_another_bot_names_does_not_run`). `$name` counts when the bot has a skill of that name that a
  user may invoke, in its folder, its home or a plugin, also one with `disable-model-invocation: true`. T3 Code
  then sends two blocks. The second begins with `/name` of the last skill named and carries all that came after
  it. The sign is any of `\p{Sc}`, at the start, after a space or after wide punctuation, with `*` and `~`
  between; the name follows the sign at once and begins with a letter or digit of ASCII (read in the source). So
  the connector puts U+2060 between such a sign and such a letter or digit, whatever stands before, in all that is
  not the owner's own word to the bot. A price as `$50` gets one too, and a command copied from there carries it.
- What else T3 Code makes of a message on its way to Claude Code hangs on how the whole message begins: `/compact`,
  `/goal`, any other `/command`, and "Ultrathink:", which it adds by the effort chosen (read in the source). What
  a bot hears in a channel begins with the connector's own words.
- **A message has at most 120,000 UTF-16 units**, counted again as its turn starts, with its citations put in.
  The turn of a longer one ends as `failed`, "Message is too long" (read in the source).

### What the owner is asked

(`contract/requests.rs`, each named test there)

- The request's own item carries `runId`, the turn that asks. The record does not.
  (`each_request_reaches_the_owner_and_each_answer_the_bot`) The connector shows a request only when
  T3 Code names its turn so and that turn is on the bot's instance, whoever began it.
  (`a_request_that_ends_elsewhere_leaves_the_app`)
- T3 Code can leave out the item of an old request, and with it which turn asked. The request's
  `createdAt` is later than the `startedAt` of the turn that asked
  (`each_request_reaches_the_owner_and_each_answer_the_bot`), and one turn runs at a time. So the
  connector takes the turn under way for it only when that began before the request.
  (`a_stop_that_comes_after_its_task_stops_no_other`)
- **The text of an approval is not all of what is asked**, while `accept` allows all of it: T3 Code
  gives Claude Code its own whole input back (read in the source). The text is the first there is of
  the input's `command`, for whatever tool; Claude Code's `title`; its `description`; its reason; and
  a summary of T3 Code's. That one is the tool's name and one of `command`, `cmd`, `script`,
  `file_path`, `path`, `filename` and `fileName`, or else the input as JSON, each cut at 400
  characters. (read in the source; the first two and the summary in
  `each_request_reaches_the_owner_and_each_answer_the_bot`) What title or description a real Claude
  Code sends is not known here: no real model was run.
- So the connector takes the input from the tool's item, and shows a request only when text and item
  together say all of it. What each kind comes to on 0.1.17:

  | The tool | What T3 Code tells of its input | The owner |
  |---|---|---|
  | Bash | the command, and the bot's own `description` of it, which the connector does not read. Not its other fields, such as `run_in_background`, `timeout` and `dangerouslyDisableSandbox`, nor the folder | reads the command, whole. **The other fields are not shown, and nothing says when there are any** |
  | A tool of an MCP server, `Read` and any other with the item `dynamic_tool` | all of it, as the bot first gave it, up to 16,384 bytes of JSON. In the place of more, `{"summary": …, "truncated": true}`, where the summary is at most 160 characters of how it begins | reads the name and all of it. With more than 16,384 bytes, is not asked: refused |
  | `WebFetch`, `WebSearch` | the address or the words, and in the text all of it up to 400 characters | reads the text, when it is all |
  | `Edit`, `Write`, `MultiEdit`, `NotebookEdit` | the path, and not the change | is not asked: refused, and the bot is told to use a command |
  | `Agent` and any other with no item | the text alone | is not asked: refused |
  | A tool server's form | its message. Not the fields: T3 Code fills in what an approval means, sends no default of the form, and cancels one that needs more (read in the source) | reads the message |

  (`each_request_reaches_the_owner_and_each_answer_the_bot`)
- `dangerouslyDisableSandbox` takes a command out of Claude Code's own sandbox, which is off unless its
  settings turn it on (read in the source). It opens nothing of the bot's confinement, which is the
  launcher's. The connector cannot refuse only the commands that carry it, since T3 Code tells of none.
- **So with `asksFirst` a bot gets an approval only for:** a command of up to 32,768 characters; a tool
  of an MCP server, `Read` and the like, whose name and whole input, with Claude Code's title when it
  has one, are 200 characters or less; `WebFetch` and `WebSearch` within 200 characters; and a tool
  server's form within 200 characters. `Edit`, `Write`, `MultiEdit`, `NotebookEdit` and `Agent` are
  always refused, and so is all that is longer. Each time the bot is told why.
- Of what is in this table, T3 Code sums up only the input of a `dynamic_tool` when it tells a client.
  A command of Claude Code goes out as it keeps it. (read in the source)
- An input that a hook changed shows in the text alone, and only when the text comes of the input.
  When text and item differ, a command is shown with both, and anything else is refused. **A change
  behind a `title` cannot be seen.**
- The app takes 200 characters of a permission. What is longer is refused, never cut, and the bot is
  told. (`a_bot_that_acts_at_once_can_ask_and_hears_why_not`)
- `cancel` ends the turn of a tool, once Claude Code ends it. For a question and a server's form the
  connector interrupts the turn, which ends the request as `cancelled`; `cancel` of a form would end
  the form alone (read in the source). (`the_owner_stops_the_task_on_any_request`)
- A provider that goes on after a `cancel` keeps its turn, and T3 Code does nothing more. The connector
  gives it three seconds and then interrupts the turn. (`a_turn_that_outlives_its_cancel_is_ended`)
  Whether a real Claude Code ever goes on is not known here.
- An answer that reaches T3 Code twice under its one id is one answer, also when T3 Code first reads it
  after the connector died. (`a_request_outlives_the_server_and_its_answer_comes_once`)
- **An approval is lost when T3 Code dies before it has it.** The card says that the owner approved,
  the request is `expired`, and the tool never ran. The terminal says so.
  (`an_approval_dies_with_t3_code`)
- A question outlives T3 Code. Its answers begin a turn in the thread's own mode and on the thread's
  own instance, so the connector sends them only while both are the bot's, and the instance is
  registered. (`a_question_outlives_t3_code`, `a_bot_that_is_to_ask_first_does_so_before_the_owner_writes`)

### Where the text of a thread goes

T3 Code gives a thread's text to an instance that no command of the connector named in these cases.

- **A title.** When the user messages of a thread so far were all T3 Code's own commands, such as
  `/compact`, the next one is sent to `textGenerationModelSelection`, `codex` unless the owner
  changed it. `titleRenamed: true` on `thread.create`, or `thread.metadata.update` with a `title`,
  stops that. The connector does the first for a thread it makes and the second for one that lacks
  the mark. (`what_the_owner_writes_reaches_no_instance_but_the_bots`,
  `a_thread_of_an_earlier_connector_gets_no_title_from_another_instance`)
- **A turn that T3 Code begins by itself.** The notice of a command or an agent in the background,
  the end of a delegated task and the turn after a usage limit run on the thread's own selection. A
  turn that goes on after a restart runs on the instance of the one that was cut, and does not go on
  when the thread is on another by then. The connector keeps the thread on the bot's instance.
  (`what_begins_without_the_owner_runs_on_the_bots_instance`)
- **What names no instance and comes while another turn runs.** The end of a delegated task, the
  notice of a monitor, a scheduled task without a selection of its own, and what any client sends
  without a `modelSelection` wait like a message. The record of their turn can name one instance, and
  T3 Code begins them on the one the thread is on by then: `queuedRunModelSelection`. The message says
  which these are, by `delegatedCompletion`, `followsThreadSelection`, or a `notification` of a monitor
  that the provider did not write. While the thread is on another instance, the connector takes them
  back before it interrupts the turn there, and says so on the terminal. **The bot is then not woken
  by them.** That does not close the time between T3 Code's taking one and the connector's taking it
  back: **one that begins in between runs outside the bot's confinement until it is interrupted**,
  like a message for another instance that begins at once. Seen with a client's message, which gets
  `followsThreadSelection`. The other two are read in the source: a test cannot send them, and T3
  Code refuses a `notification` from a client. A message for the bot's own instance that waits
  before one of these would have moved the thread back first; the later one is taken back all the
  same.
  (`what_names_no_instance_begins_where_the_thread_is`,
  `what_names_no_instance_behind_a_turn_elsewhere_never_begins`)
- **A message for another instance**, from any client with `orchestration:operate`. The provider
  there gets the whole conversation with it, and works without the bot's confinement in the mode the
  thread has, which is `full-access`. The thread itself moves to that instance when the turn begins.
  The connector takes such a message back while it waits, also one that T3 Code held over a restart, and
  with it every other turn that waits for another instance or would begin on one.
  One that begins at once is stopped as soon as the connector sees it, and by then the conversation may
  be out and something done. **While the connector is off, or has no connection, nothing stops it**: the
  turn can run to its end, and others after it. Nothing in this program closes that. At the next
  connection it tells of each on the terminal, stops what the last one left in the background, and puts
  the thread back. **If the thread was deleted meanwhile, only the deletion is told**, and not that a
  turn ran outside the confinement: no turn of a deleted thread can be read. The app shows none of what
  was said there, since the contract has no author for it but the bot.
  (`a_turn_someone_begins_on_another_instance_is_stopped`,
  `a_turn_elsewhere_while_the_server_was_off_is_told`, `a_message_behind_a_turn_elsewhere_is_answered`)
- **What the gate does of that.** While the thread, a turn under way there or the session that asks is on an
  instance that is no bot's, the node's gate answers no request, puts none aside, sets no mode and lets
  nothing go on. Each session in `providerSessions` has its `providerInstanceId`, and a request that is
  `live` names its session. A stop, an interrupt and a turn taken back pass.
  (`on_the_owners_own_instance_the_gate_only_stops`)
  A bot's instance that is not as the node made it counts as no bot's: neither the one the thread is on, nor one that
  a command names. All of it is compared but its name, its colour and whether it is on, and a field that is empty
  counts as none. `usageAccess` is left out too, see below. The program is not enough: on 0.1.17 T3 Code keeps an instance as it was
  given, its `environment` reaches the program, and `homePath` becomes its `CLAUDE_CONFIG_DIR`. What `launchArgs` does
  was not seen, and it is compared too. The gate reads the settings for it before each such command. Someone can
  still change them after that look, and T3 Code starts a turn with what the instance is when the turn begins. For a
  turn that waits behind another, that is as late as the other ends.
  (`nothing_begins_on_a_bots_instance_that_starts_another_program`,
  `nothing_names_a_bots_instance_that_starts_another_program`,
  `an_instance_with_more_than_the_node_gave_it_is_no_bots`, with the stand-in alone)
- **`usageAccess`, on a bot's instance.** T3 Code asks the owner for each instance, a bot's too, whether it may read
  its usage, and writes `allowed` or `denied` on it. By its client's code the welcome screen writes `allowed` on every
  provider that is on. So this changes nothing for a bot, and a registration keeps it: without it T3 Code asks
  again (`an_answer_about_usage_in_t3_code_stops_no_bot_and_stays`, with the stand-in; the question was seen on the
  real 0.1.17). What T3 Code does with `allowed`, by the code of 0.1.17:
  - It reads the transcripts in the owner's own `~/.claude/projects`. A bot's instance names no other folder, and the
    request on the real one named that.
  - It reads the account's id in `~/.claude.json`. When the bot's Claude Code says that it is on a subscription, it
    also takes the owner's token from `~/.claude/.credentials.json` and asks Anthropic how much is used.
  - It does both itself, outside the jail, with the login of the owner who said yes. No bot gets any of it, and the gate
    tells none of it to the central service.
  - It runs no program for it but the instance's own, to ask for the usage once more: for a bot the launcher, which
    starts the jail. On the real one no other program was seen after a yes.
- **What a message lets go.** A user's `message.dispatch` lets all go on that the thread holds, each turn on
  the instance it was queued with. So the gate lets none pass while a turn there runs or waits for an
  instance that is no bot's. The connector takes such a turn back, and the message goes after.
  (`a_message_lets_nothing_go_that_waits_for_the_owners_own_instance`)
- **What an answer runs on.** T3 Code makes a message of the answer to a request of kind `message`, and that
  names no instance. Behind another turn it gets the instance of the end of the queue, and runs on whatever the
  thread is on by then. So the gate never lets such an answer pass, only a plain "no", which begins nothing.
  The connector sends the same words, as T3 Code writes them, as a `message.dispatch` on the bot's own instance,
  and then puts the question aside. Both ids are made from the request's, so either may go again.
  (`an_answer_never_waits_for_the_owners_own_instance`, `a_question_outlives_t3_code`,
  `a_death_at_either_step_of_an_answer_doubles_and_loses_nothing`)
- **Which request T3 Code's own message answers** its id says: `async-answer:<requestId>`, and nothing after that
  on 0.1.17. The id of the turn is not in it, nor in the request's record. The connector takes it from the
  request's item, and without the item from the times: the one turn that ran at the request's `createdAt`. When
  neither says, the answer is told as of no task, which then stays open. In another form the id says nothing.
  (`a_question_outlives_t3_code`; `an_answer_in_t3_code_ends_no_turn_but_the_one_that_asked`)
- **A question whose answer went and that T3 Code does not put aside** is put aside later, under another id each
  time, since T3 Code refuses for ever an id it refused.
  (`an_answered_question_is_put_aside_once_t3_code_lets_it`)
- **What shows of that in T3 Code.** Its own app shows the question as put aside, and the answer as a message
  below it. FoldBots shows on every device that the owner answered. When someone answers in T3 Code's own app
  between the two steps, the bot gets both answers.
  (`an_end_in_t3_code_between_the_steps_takes_nothing_from_the_owner`)
- **Between the gate's look and the command.** T3 Code answers calls of one connection side by side, and has no
  command that depends on what a thread is at. So the gate lets one command at a time that looks first into a
  thread, over all its callers, and the next looks once T3 Code answered.
  (`no_command_acts_on_what_was_so_before_another`)
- **A command without an answer.** T3 Code 0.1.17 can leave one waiting without a limit: until it is done
  starting (`serverRuntimeStartup.enqueueCommand`), while the worktree of a thread is being made
  (`awaitLaunchWorktree`; the bots' threads have none), and behind the others of the same thread. None that the
  gate lets pass waits for a turn that runs: what goes to the provider is done after the answer. After 10
  seconds the gate has the next command there find out. It sends the id of the first once more, to take back a
  turn that is none. T3 Code does one command under an id and keeps its outcome, so it says that the first was
  done, or it refuses the id for ever, and the first with it. Until it says one of the two, nothing that looks
  passes in that thread, and what only stops does. The connector goes on under its next id.
  (`an_id_that_was_spent_does_nothing_more`, `a_command_without_an_answer_does_nothing_behind_the_next`,
  `a_command_that_was_done_without_an_answer_counts_for_the_next`)
- **What of that is left.** T3 Code's own app, and any other client with a session, takes no turn at the gate.
  When the owner's own instance gets something to wait in a bot's thread in the moment between a look and its
  command, a message or `queue.resume` lets that go. No word of the central service's is in it. That moment is
  one read of T3 Code's long, or as long as T3 Code takes to come to the command, and whoever has the central
  service can try as often as they like. A node service that starts again does not know which commands the one
  before it left without an answer.
- **What the gate cannot keep from it.** The mode and the words left in the thread while it was on the
  bot's own go along: the owner's instance starts in the thread's mode, `full-access` too, with the whole
  conversation before the owner's message, as a "context handoff".
  (`what_is_left_in_a_thread_goes_with_it_to_the_owners_own_instance`)
- **What a client asks for by name**: a new title, a commit message, a branch name, a review guide,
  a fork. The connector asks for none, and nothing begins them by itself.

T3 Code refuses `thread.runtime-mode.set`, and a `thread.model-selection.set` to another instance,
while a turn runs and while the session has a command or an agent in the background. Once that is
over it takes both. (`a_message_waits_out_a_mode_that_cannot_be_set`)
Such a refusal can be for a turn that T3 Code did not tell the connector of yet, as when it told of the new mode or
instance first. The connector then asks T3 Code how the turns stand, and says nothing of the refusal when one runs,
whether the mode or the instance could not be set. That order is proven with the stand-in alone
(`a_turn_that_is_not_told_yet_is_waited_for_in_silence`). On the real 0.1.17 it was not seen by itself: the line came
where it is the likely reason, in 5 of 16 runs of `a_message_waits_out_a_mode_that_cannot_be_set` over the node's gate
and in none of 16 without it, and with this cure in none of 16 over the gate.

T3 Code reads a message as a command when `/compact`, `/logout` or `/goal` begins it. `/logout` signs
the provider out, and needs a right that the connector does not have. Any other `/word` goes to the
provider as a command of its own. The connector puts a word joiner (U+2060) before the first
character of such a message, so before the slash, and it is read as words. T3 Code uses the same mark in
text it quotes, and puts it after the slash.

Between the connector's look at the settings and the start of the turn, someone with `settings:write` or `providers:manage`
can change what the bot's instance starts. For a message that waits behind another turn that time is
as long as that turn. T3 Code has no command that sends only if the instance is still the same.

## What a client can do with a bot's threads

- **A client cannot say who a thread's parent is.** T3 Code takes `delegatedFrom`, `linkOrigin`,
  `initialMessage` and `workflowRun` on a client's `thread.create` and drops them without a word: they
  are for its own tools. `launchThread` has no field for a parent.
  (`a_client_cannot_name_a_threads_parent_or_its_first_message`)
- **A `group`** holds threads together across projects, only while the owner's setting
  `threadGroupsEnabled` is on. It is off by default, and then the group is dropped without a word.
  (`a_group_is_kept_only_while_the_owner_has_groups_on`)
- **`launchThread`** makes the copy of the project, the thread and its first message under one command
  id and a thread id of the caller's. Sent again, also after a crash, it makes nothing twice. Without a
  message it makes no copy. **After a crash the message can stay without an answer**: a turn that had not begun
  ends as `cancelled`, without a `startedAt`, and the launch sent again does not begin it. **The thread can
  also stay without its copy**: `worktreePath` is null, the launch sent again makes none, and the next
  message runs in the project's own folder. Say nothing more in such a thread.
  (`a_launch_sent_again_after_a_crash_makes_one_copy_one_thread_and_one_message`)
- **The author of a client's message is always `user`**, whatever `createdBy` says, and the provider is
  told nothing else. `senderThreadId` is kept. (`a_client_cannot_say_that_a_bot_wrote_a_message`)
- **A thread's `worktreePath`** may be any folder, and its turns run there. Neither its deletion, with
  every cleaning rule on, nor `vcs.removeWorktree` with `force` took a folder T3 Code did not make.
  (`a_thread_works_in_its_bots_folder_and_no_deletion_takes_the_folder`)
- **A message brings a settled thread back.** In an archived or a deleted one it is refused.
  (`a_message_brings_back_a_settled_thread_and_no_archived_one`)
- **`importedNativeThread`** goes on with a Claude session T3 Code never saw, if the provider's own
  record of it is in the instance's home, under the folder the thread works in. Without the record a
  new session begins, and nothing says so. (`a_new_thread_goes_on_with_a_session_from_elsewhere`)
- **A message's `context`** reaches the provider, also a kind T3 Code does not know, only where the
  words name the record by a link, `[label](t3-context://v1/<kind>/<contextId>)`.
  (`the_context_of_a_message_reaches_the_provider_where_the_words_name_it`)
- **`orchestration.subscribeShell`** begins with every thread of every project. Two thousand came in one
  item. Taking a session back closes its open connections.
  (`a_revoked_session_loses_its_streams_and_a_listing_holds_two_thousand_threads`)
- **`displayName`** on a provider instance is the name shown for it.
  (`an_instance_shows_under_the_name_written_on_it`)

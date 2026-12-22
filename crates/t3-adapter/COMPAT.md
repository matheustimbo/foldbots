# T3 Code compatibility

The contract suite (`mise run contract`) passes against these versions. CI runs it against the
stable release on every pull request and push to `main` (the `adapter-contract` job). The nightly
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

Checked against stable 0.1.17 (`contract/turn.rs`), with a second stand-in,
`tests/support/scripted_claude.sh`, as the `claude` binary of one provider instance. It speaks
Claude Code's stream-json lines, calls no model, and opens no connection. What T3 Code does with
those lines is proven. That the real Claude Code sends them in the same cases is not: the shape of
each line comes from T3 Code's source and from recordings of the real one, which hold only the
mode `default` and the tool Bash.

### The run and its text

- A run's `userMessageId` names the message that started it. It is told as `starting`, `running`,
  and then how it ended, and one status can be told twice.
- `message.updated` carries the whole text each time and `streaming: true` until the message is
  whole. The text grows by paragraphs: one that has not ended is held back.
  (`a_message_grows_and_the_next_one_waits_for_the_turn_to_end`)
- A message sent with `start_immediately` while a turn runs is `queued`, and starts when that turn
  has ended (the same test).
- A turn that fails gives a turn item `error`, whose `failure` has a class and a message, and then
  the run as `failed`. (`a_turn_that_fails_says_why`)
- `thread.stop` ends the run as `interrupted` and a question it waited on as `cancelled`. The next
  message is answered. (`a_stop_ends_the_turn_and_the_question_it_waits_on`)

### What a request shows

The record comes before the item that says what is asked, so a request can read as `Ask::Unread`
for a moment. The tool's own item comes before both. The record's `nativeRequestRef` and the tool
item's `nativeItemRef` hold one id, the provider's for that use of the tool, and
`TurnWatch::tool_of` joins them. (`each_tool_waits_with_what_t3_code_knows_of_it`)

| Tool | `kind` | The request's own text | The tool's item while it waits |
|---|---|---|---|
| `Bash` | `command` | The exact command | `command_execution`, the command without the blanks around it |
| `Edit`, `Write` | `file-change` | Not what runs | `file_change`, the whole path. No content and no count of lines |
| `Read` | `file-read` | Not what runs | `dynamic_tool`, the name and the input |
| `WebFetch`, `WebSearch` | `command` | Not what runs | `web_search`, the address or the words in `patterns` |
| A tool of an MCP server | `command` | Not what runs | `dynamic_tool`, the name and the input |
| `Agent` | `command` | Not what runs | None |
| An MCP server's own form | `mcp-elicitation` | The server's message, its name in `appName` | None |
| `AskUserQuestion` | `user_input` | The questions | Not read |

- Every approval of a tool is `live` with `supportsFeedback: true`. A question and an MCP server's
  form take no feedback.
- The tool's item keeps the first input T3 Code heard. When the request then names another command,
  as after a hook changed it, the item still shows the first, and the request's text is what runs.
  `Tool::is_command` tells the two apart.
  (`a_request_can_name_another_command_than_the_tools_item`)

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
- Answers to questions reach Claude Code by each question's whole text, several joined by `, `.
  (`a_question_waits_and_its_answers_reach_the_provider`)
- A request Claude Code takes back ends as `cancelled` with no answer.
  (`a_request_the_provider_takes_back_ends_unanswered`)

### The mode of a thread

`thread.create` sets it as `runtimeMode` and `thread.runtime-mode.set` changes it. The next turn
starts Claude Code in it. (`each_mode_starts_the_provider_in_its_own`)

| `runtimeMode` | `--permission-mode` |
|---|---|
| `full-access` | `bypassPermissions`, with `--allow-dangerously-skip-permissions` |
| `auto` | `auto` |
| `auto-accept-edits` | `acceptEdits` |
| `approval-required` | `default` |

- Each comes with `--permission-prompt-tool stdio`, so Claude Code can ask in every mode, and T3
  Code raises whatever it asks. In `full-access` such an approval carries `fullAccessOverride`.
- One exception: in `full-access` T3 Code itself denies a Bash request whose reason names a
  dangerous removal, and the owner never hears of it. In `auto-accept-edits` it asks.
  (`a_dangerous_removal_is_refused_unasked_in_full_access_alone`)

### A restart of T3 Code

(`a_restart_ends_a_waiting_approval_and_keeps_a_question`,
`a_crash_expires_a_waiting_approval_and_keeps_a_question`,
`a_setting_decides_whether_a_cut_turn_goes_on`)

- A waiting approval is over: `cancelled` when T3 Code was told to stop, `expired` when it was
  killed, with no answer either way. A late answer is refused as ended. Its run is `cancelled` and
  does not go on.
- A waiting question stays `pending` under the same id, and its response capability becomes
  `message`. Its answers begin a new run, whose message T3 Code writes. It can also be dismissed,
  which ends it as `resolved` with the decision `cancel`.
- Any other turn that was cut goes on by itself in a new run, whose `restartContinuationOfRunId`
  names the cut one, while the setting `continueThreadsAfterServerUpdate` is on. It is on by
  default. A turn the provider had not begun does not go on (read in the source).
- A message that was queued stays `queued` with `queueHeld: true`. The owner's next message is
  answered first, and lets the held one go after it.
- T3 Code resumes Claude Code's session only when it finds the session's transcript in the
  provider's home. The stand-in keeps none, so T3 Code began a new session and wrote the old
  conversation into its first prompt.

## The broker's engine

Checked against stable 0.1.17 only (`engine_contract` in `tests/contract.rs`).

- `t3 thread list --project=<id> --json` prints an array whose entries name the thread
  `threadId` (not `id`), with `projectId` and `title` among many other fields, and lists only
  the project's threads. `--project=<id>` and `--project <id>` read the same. A project id T3 Code
  does not have exits 1. (`a_listing_has_the_shape_the_engine_reads`)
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

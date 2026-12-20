// The kinds a decoded envelope holds, as one line. Mirrors label.rs in crates/client-contract:
// every union tag and enum value on the way down, with `?` in front of an unknown one.
//
// Every switch is exhaustive with no wildcard, so a new kind in the contract stops this file
// from compiling. `client-contract-check` proves it by analyzing it against a grown schema.

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

String describeCommand(CommandEnvelope envelope) => switch (envelope.command) {
  PostMessage() => 'postMessage',
  AnswerAuthorization(:final decision) =>
    'answerAuthorization ${_decision(decision)}',
  RenameBot() => 'renameBot',
  CommandUnknown(:final raw) => _unknown(raw, 'type'),
};

String describeEvent(EventEnvelope envelope) => switch (envelope.event) {
  MessageAdded(:final author) => 'messageAdded ${_author(author)}',
  MessageDelta() => 'messageDelta',
  TaskStateChanged(:final state) => 'taskStateChanged ${_taskState(state)}',
  AuthorizationPending() => 'authorizationPending',
  EventUnknown(:final raw) => _unknown(raw, 'type'),
};

String _author(Author author) => switch (author) {
  PersonAuthor() => 'person',
  BotAuthor() => 'bot',
  AuthorUnknown(:final raw) => _unknown(raw, 'kind'),
};

String _taskState(TaskState state) => switch (state) {
  TaskStateWaiting() => 'waiting',
  TaskStateRunning() => 'running',
  Suspension(:final reason) => 'suspended ${_reason(reason)}',
  TaskStateFinished() => 'finished',
  TaskStateUnknown(:final raw) => _unknown(raw, 'state'),
};

String _decision(Decision decision) => switch (decision) {
  DecisionKnown.approve => 'approve',
  DecisionKnown.deny => 'deny',
  DecisionUnknown(:final raw) => '?$raw',
};

String _reason(SuspendReason reason) => switch (reason) {
  SuspendReasonKnown.awaitingAuthorization => 'awaitingAuthorization',
  SuspendReasonKnown.rateLimited => 'rateLimited',
  SuspendReasonKnown.serverOffline => 'serverOffline',
  SuspendReasonUnknown(:final raw) => '?$raw',
};

String _unknown(Map<String, Object?> raw, String tag) => '?${raw[tag] ?? ''}';

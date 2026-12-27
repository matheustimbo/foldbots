import 'package:foldbots_client/foldbots_client.dart';

import '../../store/memory.dart';
import '../talk/filled.dart';
import '../talk/memory.dart';

/// Everything the owner wrote that nothing has taken yet, to copy before the page goes: `unsentText` of `memory.ts`.
String unsentText(PageMemory memory, ClientState state) {
  final TalkMemory(:drafts, :filled) = memory.one(TalkMemory.new);
  final typed = memory.one(Typed.new).texts.values;
  final draft = state.draft;
  final channel = state.channelDraft;
  final edit = state.edit;
  final edited = edit == null ? null : changesOf(state, edit);
  String chosen(List<String> labels, String? ownWords) => [...labels, ownWords ?? ''].join('\n');
  return [
    for (final (:text, to: _) in drafts.values) text,
    for (final sent in state.outgoing)
      if (sent.status is! Accepted) sent.text,
    for (final Answer(:status, :reply) in state.answers.values)
      if (status is! Accepted)
        ...switch (reply) {
          Replies(:final replies) => [for (final each in replies) chosen(each.chosen, each.ownWords)],
          DenialNote(:final note) => [note],
          _ => const <String>[],
        },
    for (final request in state.requests)
      if (filled[request.requestId] case final letter?) ...[
        letter.note,
        for (final FilledQuestion(chosen: labels, :ownWords) in letter.questions) chosen(labels, ownWords),
      ],
    if (draft != null && draft.touched) ...[draft.name, draft.job],
    if (channel != null && _isRenamed(channel)) channel.name,
    ?edited?.name,
    ?edited?.job,
    ...typed,
  ].map((text) => text.trim()).where((text) => text.isNotEmpty).join('\n\n');
}

/// With its own bots, all that can be other than it was is its name.
bool _isRenamed(ChannelDraft draft) => isChannelChanged(draft.copyWith(botIds: draft.of?.botIds ?? const []));

/// A bot or a channel being made or changed is more than its texts, and no copy keeps it.
bool losesForm(ClientState state) =>
    (state.draft?.touched ?? false) ||
    hasBotEdit(state) ||
    switch (state.channelDraft) {
      null => false,
      final draft => isChannelChanged(draft),
    };

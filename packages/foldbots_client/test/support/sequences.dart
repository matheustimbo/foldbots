// The contract's recorded sequences, and what they record of a client's state.
import 'dart:convert';
import 'dart:io';

import 'package:foldbots_client/foldbots_client.dart';

typedef Json = Map<String, Object?>;

const _contract = '../../crates/client-contract';

/// The cases the contract writes for every client.
Json contractCases() => _read(File('$_contract/cases.json'));

/// By the name of the file.
Map<String, Json> sequences() {
  final files =
      Directory('$_contract/sequences')
          .listSync()
          .whereType<File>()
          .where((f) => f.path.endsWith('.json'))
          .toList()
        ..sort((a, b) => a.path.compareTo(b.path));
  return {for (final f in files) f.uri.pathSegments.last: _read(f)};
}

Json _read(File file) => jsonDecode(file.readAsStringSync()) as Json;

/// The sequences of an update. The client holds nothing of one yet, and sends none of its commands:
/// that is the next piece of work. Until then these are compared in all but `update`, and are not
/// replayed over a socket.
const ofUpdates = {
  'update_at_the_computer.json',
  'update_changes_while_away.json',
  'update_fails_and_nothing_changed.json',
  'update_goes_back.json',
  'update_offer_gone.json',
  'update_two_devices.json',
};

/// What the sequence [name] records in the end, as far as this client holds it.
Json expectedOf(String name, Json sequence) => {
  ...sequence['expected']! as Json,
  if (ofUpdates.contains(name)) 'update': null,
};

/// [sequence]'s steps, in order.
List<Json> stepsOf(Json sequence) =>
    (sequence['steps']! as List<Object?>).cast<Json>();

Json _asked(RequestSummary r) => {
  'requestId': r.requestId.value,
  'kind': r.kind?.toJson(),
  'place': r.place?.toJson(),
};

/// What a sequence records of a client's state.
Json recorded(ClientState state) => {
  'clientId': state.clientId?.value,
  'position': state.position == null ? '' : '${state.position}',
  'stale': [
    if (state.owed.state) 'state',
    for (final id in state.owed.pages) 'page ${id.value}',
  ]..sort(),
  'bots': {for (final b in state.bots) b.botId.value: b.activity.toJson()},
  'channels': {
    for (final c in state.channels)
      c.channelId.value: {
        'unread': c.unread,
        'readUpTo': c.readUpTo?.value,
        'lastMessageId': c.lastMessage?.messageId.value,
        'page': _pageOf(state, c.channelId),
        'ended': _endedOf(state, c.channelId),
      },
  },
  'requests': [
    for (final r in state.requests)
      {
        ..._asked(r),
        'detail':
            (state.details[r.requestId]?.request.toJson()['detail']
                as Json?)?['kind'],
      },
  ],
  'spaceFull': state.spaceFull,
  'away': switch (state.away) {
    null => null,
    final away => {'since': away.since.value, 'dismissed': away.dismissed},
  },
  'devices': state.devices?.map((d) => d.toJson()).toList(),
  'removedBots': state.removedBots
      ?.map(
        (b) => {
          'botId': b.botId.value,
          'channelId': b.channelId.value,
          'notice': b.folderNotice?.folderName.value,
          'page': _pageOf(state, b.channelId),
        },
      )
      .toList(),
  // See [ofUpdates].
  'update': null,
  'notices': {
    for (final HeldNotice(:bot, :notice, :behind) in folderNotices(state))
      bot.botId.value: {
        'noticeId': notice.noticeId.value,
        'folder': notice.folderName.value,
        'waiting': notice.waiting,
        'behind': behind?.map((n) => n.folderName.value).toList(),
      },
  },
};

List<Json>? _pageOf(ClientState state, ChannelId id) => state
    .histories[id]
    ?.messages
    .map(
      (m) => {
        'messageId': m.messageId.value,
        'text': m.text,
        'state': m.state.toJson(),
        'failure': m.failure?.toJson(),
      },
    )
    .toList();

List<Json>? _endedOf(ClientState state, ChannelId id) {
  final page = state.endedPages[id];
  if (page == null || page.isStale) return null;
  return [
    for (final EndedRequest(:request, :resolution) in page.requests)
      {..._asked(request), 'resolution': resolution.toJson()['by']},
  ];
}

/// The names a sequence gives to what the client's one link, and its one new bot, came to. It holds
/// one of each at a time, and a sequence records every one.
final class Notes {
  final links = <String, Object?>{};
  final made = <String, Object?>{};

  void take(ClientState state) {
    switch (state.link) {
      case LinkOpen(:final linkId):
        links[linkId.value] = 'open';
      case LinkEnded(:final linkId, :final ending):
        links[linkId.value] = switch (ending) {
          LinkUsed(:final clientId) => 'used ${clientId.value}',
          // That it was this screen that cancelled it is the client's own to know.
          LinkOver.cancelledHere => 'cancelled',
          final LinkOver over => over.name,
        };
      default:
    }
    final making = state.making;
    if (making?.made case final bot?) {
      made[making!.commandId.value] =
          '${bot.botId.value} ${bot.channelId.value}';
    }
  }
}

/// How a sequence names the answer to a command.
String outcomeOf(Reply reply) => switch (reply) {
  CommandAccepted(alreadyApplied: true) => 'alreadyApplied',
  CommandAccepted() => 'accepted',
  CommandRejected(:final reason) => 'rejected ${reason.toJson()}',
  _ => 'answered',
};

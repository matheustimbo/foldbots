// Replays every recorded sequence with the generated Dart and compares the state a client
// holds at the end with the one the sequence expects. The client rules of the stream are written
// on EventEnvelope in crates/client-contract/src/event.rs, on the events and replies they name,
// and the replayed state on crates/client-contract/src/bin/client-contract/sequences.rs.
//
//   dart run tool/replay.dart <sequences-dir>

import 'dart:convert';
import 'dart:math';
import 'dart:io';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

void main(List<String> args) {
  if (args.length != 1) {
    stderr.writeln('usage: dart run tool/replay.dart <sequences-dir>');
    exit(2);
  }
  final files =
      Directory(args.single)
          .listSync()
          .whereType<File>()
          .where((f) => f.path.endsWith('.json'))
          .toList()
        ..sort((a, b) => a.path.compareTo(b.path));
  if (files.isEmpty) {
    stderr.writeln('FAIL dart: no sequence in ${args.single}');
    exit(1);
  }
  var failed = 0;
  for (final file in files) {
    final name = file.uri.pathSegments.last;
    final sequence =
        jsonDecode(file.readAsStringSync()) as Map<String, Object?>;
    final steps = sequence['steps']! as List<Object?>;
    for (final (i, step) in steps.cast<Map<String, Object?>>().indexed) {
      if (step['step'] != 'holds') continue;
      final want = step['state']! as Map<String, Object?>;
      final held = replay(steps.sublist(0, i));
      final got = {for (final member in want.keys) member: held[member]};
      if (_canon(got) != _canon(want)) {
        failed++;
        stderr.writeln(
          'FAIL dart $name step $i\n  expected: ${_canon(want)}\n  got:      ${_canon(got)}',
        );
      }
    }
    final got = _canon(replay(steps));
    final want = _canon(sequence['expected']);
    if (got == want) {
      print('   ok: dart replays $name');
    } else {
      failed++;
      stderr.writeln('FAIL dart $name\n  expected: $want\n  got:      $got');
    }
  }
  if (failed > 0) exit(1);
}

/// JSON with every object's keys in order, so two values compare as text.
String _canon(Object? value) => jsonEncode(_sorted(value));

Object? _sorted(Object? value) => switch (value) {
  Map<String, Object?>() => {
    for (final key in value.keys.toList()..sort()) key: _sorted(value[key]),
  },
  List<Object?>() => value.map(_sorted).toList(),
  _ => value,
};

final class _Held {
  _Held(Message m)
    : messageId = m.messageId.value,
      text = m.text,
      state = m.state.toJson(),
      failure = m.failure?.toJson();
  final String messageId;
  String text;
  String state;
  String? failure;
  Map<String, Object?> toJson() => {
    'messageId': messageId,
    'text': text,
    'state': state,
    'failure': failure,
  };
}

/// A request the client holds, open or ended.
final class _Asked {
  _Asked(RequestSummary r)
    : id = r.requestId.value,
      openedAt = r.openedAt.value,
      kind = r.kind?.toJson(),
      place = r.place?.toJson();
  final String id;

  /// The recordings write every time in one form, so their order is the text's.
  final String openedAt;
  final String? kind;
  final Map<String, Object?>? place;

  /// The kind of its detail, once read.
  String? detail;

  /// How it ended, once it did.
  String? resolution;
  Map<String, Object?> toJson() => {
    'requestId': id,
    'kind': kind,
    'place': place,
    if (resolution case final by?) 'resolution': by else 'detail': detail,
  };
}

String _endingOf(DeviceLinkEnding ending) => switch (ending) {
  UsedLink(:final clientId) => 'used ${clientId.value}',
  _ => ending.toJson()['how']! as String,
};

String? _by(Resolution resolution) => resolution.toJson()['by'] as String?;

final class _Channel {
  _Channel(Channel c, [_Channel? now])
    : unread = c.unread,
      readUpTo = c.readUpTo?.value,
      lastMessageId = c.lastMessage?.messageId.value,
      page = now?.page,
      ended = now?.ended,
      olderEnded = now?.olderEnded ?? false;
  int unread;
  String? readUpTo;
  String? lastMessageId;

  /// The history the client holds, oldest first. Null until a page arrives.
  List<_Held>? page;

  /// The requests that no longer wait, the one opened first first. Null until a page arrives.
  List<_Asked>? ended;

  /// The page of them says that older ones exist.
  bool olderEnded;
  Map<String, Object?> toJson() => {
    'unread': unread,
    'readUpTo': readUpTo,
    'lastMessageId': lastMessageId,
    'page': page?.map((m) => m.toJson()).toList(),
    'ended': ended?.map((r) => r.toJson()).toList(),
  };
}

/// A bot that was removed, with the history of its conversation that the client holds.
final class _Removed {
  _Removed(this.bot, [this.page]);
  RemovedBot bot;
  List<_Held>? page;
  Map<String, Object?> toJson() => {
    'botId': bot.botId.value,
    'channelId': bot.channelId.value,
    'notice': bot.folderNotice?.folderName.value,
    'page': page?.map((m) => m.toJson()).toList(),
  };
}

/// What the client holds of an update. A lost connection leaves it as it is.
final class _HeldUpdate {
  /// The version that ran when the page read its first state.
  RunningVersionId? first;
  Update? now;

  void told(Update? update) {
    first ??= update?.running.versionId;
    now = update;
  }

  Map<String, Object?>? line(String? me) {
    final now = this.now;
    if (now == null) return null;
    // Null is somebody at the computer.
    Map<String, Object?>? deviceOf(UpdateDevice? by) => switch (by) {
      null => null,
      _ => {'name': by.deviceName, 'own': by.clientId.value == me},
    };
    Map<String, Object?>? runOf(UpdateRun? run) => switch (run) {
      null => null,
      _ => {
        'runId': run.runId.value,
        'by': deviceOf(run.by),
        'at': run.at.value,
      },
    };
    return {
      'version': now.running.versionId.value,
      'newPage': now.running.versionId != first,
      'phase': now.phase.toJson(),
      'since': now.since.value,
      'run': runOf(now.run),
      'look': switch (now.look) {
        null => null,
        final look => look.failed ? 'failed' : 'answered',
      },
      'offer': switch (now.offer) {
        null => null,
        final o => {
          'offerId': o.offerId.value,
          'needsComputer': o.needsComputer?.toJson(),
        },
      },
      'last': switch (now.last) {
        null => null,
        final last => {
          'run': runOf(last.run),
          'ended': [last.result.toJson(), ?last.problem?.toJson()].join(' '),
        },
      },
      'left': switch (now.left) {
        null => null,
        final left => {'run': runOf(left.run), 'by': deviceOf(left.by)},
      },
      'notice': switch (now.notices
          .where((n) => n.clientId.value != me)
          .firstOrNull) {
        null => null,
        final n => {
          'noticeId': n.noticeId.value,
          'device': n.deviceName,
          'waiting': n.waiting,
        },
      },
    };
  }
}

/// Notices by the id of their bot.
typedef _Notices = Map<String, FolderNotice>;

void _setNotice(_Notices notices, BotId bot, FolderNotice? notice) =>
    notice == null
    ? notices.remove(bot.value)
    : notices[bot.value] = notice;

/// `items` with an older page in front of its anchor, or as they are when the anchor is gone.
List<T>? _inFront<T>(List<T>? items, List<T> page, bool Function(T) isAnchor) {
  final at = items?.indexWhere(isAnchor) ?? -1;
  return items != null && at >= 0 ? [...page, ...items.sublist(at)] : items;
}

/// The state a client holds after the steps, in the shape of a sequence's `expected`.
Map<String, Object?> replay(List<Object?> steps) {
  BigInt? position;
  var ignored = 0;
  String? clientId;
  final stale = <String>{};
  var bots = <String, String>{};
  var channels = <String, _Channel>{};
  var requests = <_Asked>[];
  bool? spaceFull;
  Map<String, Object?>? away;
  List<Object?>? devices;
  // How each link this client made stands, by its id: open, how it ended, or over.
  final links = <String, String>{};
  List<_Removed>? removedBots;
  // The notice of each bot in `bots`, and of each removed bot told of apart from `removedBots`.
  var liveNotices = <String, FolderNotice>{};
  var noticesApart = <String, FolderNotice>{};
  // All of a bot, as the client last read them.
  final allNotices = <String, List<FolderNotice>>{};
  // What the next `readRemovedBotNotices` sends as `before`, and none when there is no more to read,
  // with the pages asked since the last state.
  BotId? noticesBefore;
  final noticePages = <String>{};
  final update = _HeldUpdate();
  // The ids of what a command made, by the command's.
  final made = <String, String>{};
  final commands = <String, String>{};
  // How long the client heard nothing on the connection it has: since the last frame, or since
  // the ping when one waits.
  var connected = false;
  var pinged = false;
  var quiet = 0;
  // How long it waits after a ping: longer on connections after one it gave up.
  var patience = giveUpAfterMs;
  var pings = 0;
  var givenUp = 0;
  // The `before` of each page asked, by command id, null for the newest one: the newest page replaces what the client holds; an older one goes in front of its anchor, or is dropped
  // when the client no longer holds the anchor.
  final anchors = <String, String?>{};

  // An event that names a bot, channel, or request the client should hold and does not.
  void lost() => stale.add('state');
  _Held? message(ChannelId channel, MessageId id) {
    for (final m in channels[channel.value]?.page ?? const <_Held>[]) {
      if (m.messageId == id.value) return m;
    }
    return null;
  }

  void end(
    ChannelId channel,
    MessageId id,
    int length,
    String to, [
    FailureReason? reason,
  ]) {
    final m = message(channel, id);
    if (m == null || m.state != 'writing') return;
    if (m.text.runes.length == length) {
      m.state = to;
      m.failure = reason?.toJson();
    } else {
      stale.add('page ${channel.value}');
    }
  }

  for (final raw in steps) {
    final step = raw as Map<String, Object?>;
    switch (step['step']) {
      case 'send':
        final envelope = CommandEnvelope.fromText(jsonEncode(step['envelope']));
        switch (envelope.command) {
          case ReadMessages(:final before):
            anchors[envelope.commandId.value] = before?.value;
          case ReadEndedRequests(:final before):
            anchors[envelope.commandId.value] = before?.value;
          case ReadRemovedBots(:final before):
            anchors[envelope.commandId.value] = before?.value;
          case ReadRemovedBotNotices(:final before):
            if (before == null || before != noticesBefore) {
              throw StateError(
                '${envelope.commandId.value} asks before ${before?.value}, and the rules say ${noticesBefore?.value}',
              );
            }
            noticePages.add(envelope.commandId.value);
          default:
            break;
        }
        continue;
      case 'holds':
        continue; // main checks it
      case 'silence':
        if (!connected) continue;
        quiet += step['ms']! as int;
        if (!pinged && quiet >= pingAfterMs) {
          quiet -= pingAfterMs;
          pinged = true;
          pings++;
        }
        if (pinged && quiet >= patience) {
          connected = false;
          patience = min(giveUpAfterMaxMs, 2 * patience);
          givenUp++;
        }
        continue;
      case final kind:
        if (kind == 'receive' && pinged && quiet < giveUpAfterMs) {
          patience = giveUpAfterMs;
        }
        pinged = false;
        quiet = 0;
        if (kind != 'receive') {
          connected = kind == 'connect'; // nothing held changes
          continue;
        }
    }
    switch (ServiceFrame.fromText(jsonEncode(step['envelope']))) {
      case ReplyEnvelope(:final commandId, :final reply):
        var outcome = 'answered';
        switch (reply) {
          case Welcome(clientId: final id):
            clientId = id.value;
          case StateRead():
            position = reply.position;
            stale.clear();
            bots = {
              for (final b in reply.bots) b.botId.value: b.activity.toJson(),
            };
            channels = {
              for (final c in reply.channels) c.channelId.value: _Channel(c),
            };
            requests = reply.requests.map(_Asked.new).toList();
            removedBots = reply.removedBots?.map(_Removed.new).toList();
            liveNotices = {
              for (final b in reply.bots) b.botId.value: ?b.folderNotice,
            };
            noticesApart = {
              for (final n in reply.removedBotNotices ?? const <Never>[])
                n.bot.botId.value: n.notice,
            };
            noticesBefore = (reply.olderRemovedBotNotices ?? false)
                ? reply.removedBotNotices?.firstOrNull?.bot.botId
                : null;
            noticePages.clear();
            spaceFull = reply.spaceFull;
            update.told(reply.update);
            devices = reply.devices?.map((d) => d.toJson()).toList();
            // One held as open that the state does not name ended while the client was away.
            links.updateAll((_, how) => how == 'open' ? 'over' : how);
            if (reply.openLinkId case final open?) links[open.value] = 'open';
            away = switch (reply.away) {
              null => null,
              final a => {'since': a.since.value, 'dismissed': a.dismissed},
            };
          case MessagesRead(:final channelId, :final messages):
            final read = messages.map(_Held.new).toList();
            final anchor = anchors[commandId.value];
            List<_Held>? placed(List<_Held>? held) => anchor == null
                ? read
                : _inFront(held, read, (m) => m.messageId == anchor);
            if (channels[channelId.value] case final channel?) {
              channel.page = placed(channel.page);
              if (anchor == null) stale.remove('page ${channelId.value}');
            } else {
              for (final bot in removedBots ?? const <_Removed>[]) {
                if (bot.bot.channelId == channelId) bot.page = placed(bot.page);
              }
            }
          case RemovedBotsRead(removedBots: final read):
            final page = read.map(_Removed.new).toList();
            final anchor = anchors[commandId.value];
            removedBots = anchor == null
                ? page
                : _inFront(
                    removedBots,
                    page,
                    (b) => b.bot.botId.value == anchor,
                  );
          case FolderNoticesRead(:final botId, :final notices):
            allNotices[botId.value] = notices;
          case RemovedBotNoticesRead(:final notices, :final hasOlder):
            for (final n in notices) {
              noticesApart[n.bot.botId.value] = n.notice;
            }
            if (noticePages.contains(commandId.value)) {
              noticesBefore = hasOlder ? notices.firstOrNull?.bot.botId : null;
            }
          case BotMade(:final botId, :final channelId):
            made[commandId.value] = '${botId.value} ${channelId.value}';
          case ChannelMade(:final channelId):
            made[commandId.value] = channelId.value;
          case SpaceMade(:final spaceId):
            made[commandId.value] = spaceId.value;
          case FoldersRead() ||
              BotSettingsRead() ||
              TasksRead() ||
              TaskRead() ||
              RoutinesRead() ||
              RoutineRunsRead() ||
              MessageFilesRead() ||
              RoutineCreated():
            break; // nothing the state holds
          case EndedRequestsRead(
            :final channelId,
            requests: final read,
            :final hasOlder,
          ):
            final channel = channels[channelId.value];
            if (channel == null) break;
            final page = [
              for (final r in read)
                _Asked(r.request)..resolution = _by(r.resolution),
            ];
            final anchor = anchors[commandId.value];
            if (anchor != null &&
                !(channel.ended?.any((r) => r.id == anchor) ?? false)) {
              break;
            }
            channel.olderEnded = hasOlder;
            channel.ended = anchor == null
                ? page
                : _inFront(channel.ended, page, (r) => r.id == anchor);
          case RequestRead(:final request):
            final i = requests.indexWhere(
              (r) => r.id == request.requestId.value,
            );
            if (i >= 0) {
              requests[i].detail = request.detail.toJson()['kind'] as String?;
            }
          case DevicesRemoved():
            break; // `devicesChanged` says the same to every client
          case DeviceLinkMade(:final linkId):
            links[linkId.value] = 'open';
          case CommandAccepted(:final alreadyApplied):
            outcome = alreadyApplied ? 'alreadyApplied' : 'accepted';
          case CommandRejected(:final reason):
            outcome = 'rejected ${reason.toJson()}';
          case ReplyUnknown():
            break; // a reply this build does not know still answers the command
        }
        commands[commandId.value] = outcome;
      case EventEnvelope(:final seq, :final event):
        if (position case final p? when seq <= p) {
          ignored++;
          continue;
        }
        position = seq;
        switch (event) {
          case MessageCreated(message: final m):
            final channel = channels[m.channelId.value];
            if (channel == null) {
              lost();
            } else {
              channel.page
                ?..removeWhere((h) => h.messageId == m.messageId.value)
                ..add(_Held(m));
            }
          case MessageAppended(
            :final channelId,
            :final messageId,
            :final offset,
            :final text,
          ):
            if (!channels.containsKey(channelId.value)) {
              lost();
              break;
            }
            final m = message(channelId, messageId);
            if (m == null || m.state != 'writing') break;
            final length = m.text.runes.length;
            if (offset == length) {
              m.text += text;
            } else if (offset + text.runes.length > length) {
              stale.add('page ${channelId.value}');
            }
          case MessageFinished(
            :final channelId,
            :final messageId,
            :final length,
          ):
            end(channelId, messageId, length, 'complete');
          case MessageFailed(
            :final channelId,
            :final messageId,
            :final length,
            :final reason,
          ):
            end(channelId, messageId, length, 'failed', reason);
          case ChannelPreviewChanged(:final channelId, :final preview):
            final channel = channels[channelId.value];
            if (channel == null) {
              lost();
            } else {
              channel.lastMessageId = preview.messageId.value;
            }
          case UnreadChanged(:final channelId, :final unread, :final readUpTo):
            final channel = channels[channelId.value];
            if (channel == null) {
              lost();
            } else {
              channel
                ..unread = unread
                ..readUpTo = readUpTo?.value;
            }
          case BotChanged(:final bot):
            bots[bot.botId.value] = bot.activity.toJson();
            _setNotice(liveNotices, bot.botId, bot.folderNotice);
          case BotActivityChanged(:final botId, :final activity):
            if (!bots.containsKey(botId.value)) {
              lost();
            } else {
              bots[botId.value] = activity.toJson();
            }
          case BotRequestOpened(:final request):
            if (!requests.any((r) => r.id == request.requestId.value)) {
              requests.add(_Asked(request));
            }
          case BotRequestResolved(
            :final requestId,
            :final channelId,
            :final resolution,
          ):
            final i = requests.indexWhere((r) => r.id == requestId.value);
            if (i < 0) {
              lost();
              break;
            }
            final request = requests.removeAt(i)..resolution = _by(resolution);
            final channel = channels[channelId.value];
            final ended = channel?.ended;
            if (channel == null || ended == null) break;
            final at = ended.indexWhere(
              (r) => r.openedAt.compareTo(request.openedAt) > 0,
            );
            if (at == 0 && channel.olderEnded) {
              break; // it comes with the older page
            }
            ended.insert(at < 0 ? ended.length : at, request);
          case ChannelChanged(:final channel):
            channels.update(
              channel.channelId.value,
              (now) => _Channel(channel, now),
              ifAbsent: () => _Channel(channel),
            );
          case ChannelRemoved(:final channelId):
            channels.remove(channelId.value);
          case BotRemoved(:final bot):
            final wasThere = bots.remove(bot.botId.value) != null;
            liveNotices.remove(bot.botId.value);
            if (noticesApart.containsKey(bot.botId.value)) {
              _setNotice(noticesApart, bot.botId, bot.folderNotice);
            }
            final page = channels.remove(bot.channelId.value)?.page;
            final removed = removedBots ??= [];
            final i = removed.indexWhere((b) => b.bot.botId == bot.botId);
            if (i >= 0) {
              removed[i].bot = bot;
            } else if (wasThere) {
              removed.add(_Removed(bot, page));
            } // or it was removed before those the client holds, and comes with their page
          case SpaceFullChanged(:final full):
            spaceFull = full;
          case UpdateChanged(update: final changed):
            update.told(changed);
          case DevicesChanged(devices: final changed):
            devices = changed.map((d) => d.toJson()).toList();
          case DeviceLinkEnded(:final linkId, :final ending):
            if (links.containsKey(linkId.value)) {
              links[linkId.value] = _endingOf(ending);
            } // or another device's
          case AwayDismissed(:final since):
            if (away?['since'] == since.value) away!['dismissed'] = true;
          default:
            break; // version 1 kinds, kinds this build does not know, and what the state does not hold
        }
    }
  }
  final notices = {...noticesApart, ...liveNotices};
  for (final b in removedBots ?? const <_Removed>[]) {
    _setNotice(notices, b.bot.botId, b.bot.folderNotice);
  }
  return {
    'clientId': clientId,
    'position': position?.toString() ?? '',
    'ignored': ignored,
    'stale': stale.toList()..sort(),
    'bots': bots,
    'channels': {
      for (final MapEntry(:key, :value) in channels.entries)
        key: value.toJson(),
    },
    'requests': requests.map((r) => r.toJson()).toList(),
    'spaceFull': spaceFull,
    'liveness': {'pings': pings, 'givenUp': givenUp},
    'away': away,
    'devices': devices,
    'links': links,
    'removedBots': removedBots?.map((b) => b.toJson()).toList(),
    'notices': {
      for (final MapEntry(:key, value: n) in notices.entries)
        if (n.clientId.value != clientId || n.waiting > 0)
          key: {
            'noticeId': n.noticeId.value,
            'folder': n.folderName.value,
            'waiting': n.waiting,
            'behind': switch (allNotices[key]) {
              [final first, ...final behind]
                  when first.noticeId == n.noticeId &&
                      first.waiting == n.waiting =>
                [for (final b in behind) b.folderName.value],
              _ => null,
            },
          },
    },
    'update': update.line(clientId),
    'made': made,
    'commands': commands,
  };
}

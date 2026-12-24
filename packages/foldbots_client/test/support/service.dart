// An in-memory stand-in for the central service. It speaks the contract as frames of text, so the
// client reads it with the same decoders it reads a socket with. The port of the parts of
// apps/web/mock/service.ts that these tests need.
import 'dart:async';
import 'dart:convert';
import 'dart:math';

import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/src/collections.dart';
import 'package:foldbots_client/src/history.dart';

import 'computer.dart';
import 'updater.dart';

part 'service_bots.dart';

const owner = PersonId('person-owner');

/// The client every connection belongs to.
const thisClient = ClientId('client-this-device'); // `here` in updater.dart

/// Messages in a page: the contract's most.
const pageSize = 16;

/// Requests in a page of those that ended: fewer than the contract's most, so a test reaches the
/// second one.
const endedPageSize = 4;
const linkLastsMs = 5 * 60000;
const _commandIdMin = 22;
const _oldestVersion = 2;

/// What the service starts with. The messages and the requests are the oldest first.
typedef Seed = ({
  List<Bot> bots,
  List<Channel> channels,
  List<Message> messages,
  List<BotRequest> requests,
  AwayNotice? away,
  List<Device>? devices,
});

/// The time the service starts at.
final serviceStart = DateTime.utc(2026, 12, 21, 10);
Timestamp stamp(DateTime at) => Timestamp(at.toUtc().toIso8601String());

final class _Open {
  _Open(this.handlers);
  final TransportHandlers handlers;
  bool isGreeted = false;
}

final class FakeService implements Transport {
  FakeService(
    Seed seed, {
    int Function()? clock,
    void Function(void Function() run, int ms)? schedule,
    int? version,
    Five five = const Five(),
    UpdateSeed? update,
    this.clientId = thisClient,
  }) : _time = clock ?? (() => 0),
       _schedule = schedule ?? ((_, _) {}),
       _bots = seed.bots,
       _channels = seed.channels,
       _messages = seed.messages,
       _requests = seed.requests,
       _away = seed.away,
       version = version ?? (update == null ? 5 : 6),
       _abilities = [
         ...five.abilities,
         if (update != null) AbilityKnown.updates,
       ],
       _computer = FakeComputer(five.folders, five.moreFolders),
       _notices = {...five.notices},
       _removedBots = five.removedBots,
       _hadBots =
           five.hadBots ??
           (seed.bots.isNotEmpty || five.removedBots.isNotEmpty) {
    _devices =
        seed.devices ??
        [
          Device(
            clientId: clientId,
            name: 'This one',
            addedAt: _at,
            lastSeenAt: _at,
            way: DeviceWayKnown.network,
            noticed: true,
          ),
        ];
    seed.requests.forEach(_place);
    if (update != null) {
      updater = FakeUpdater(
        update,
        now: () => serviceStart.millisecondsSinceEpoch + _clock(),
        isComputerAway: () => _isComputerAway,
        tell: (update) => emit(UpdateChanged(update: update)),
        stop: (stopped) {
          _refusesConnections = stopped;
          if (stopped) dropConnections();
        },
      );
    }
  }

  /// What the computer does about versions, and what the other devices ask of it. Null: the service
  /// tells nothing of an update.
  FakeUpdater? updater;

  /// Who the device that connects is here: each service draws its own.
  final ClientId clientId;

  final int Function() _time;

  /// How long the device slept, with its clock standing still.
  int slept = 0;
  int _clock() => _time() + slept;
  final void Function(void Function() run, int ms) _schedule;

  /// The contract version it speaks. As an older service, it says nothing that one does not know.
  int version;

  /// Every command that arrived, in order.
  final commands = <CommandEnvelope>[];
  final _open = <_Open>{};
  final _applied = <CommandId>{};
  final _tooFull = <CommandId, CommandRejection>{};
  final _tokens = <ApprovalToken, BotRequestId>{};
  final _places = <BotRequestId, RequestPlace>{};
  final _refusals = <({CommandRejected reply, Type? type})>[];

  /// What each command that made a bot or a channel was answered with.
  final _made = <CommandId, Reply>{};

  /// The kinds of command that get no answer for now, and those that wait for one.
  final _held = <Type>{};
  List<(_Open, CommandEnvelope)> _waiting = [];

  // Of version 5: see service_bots.dart.
  List<Ability> _abilities;
  final FakeComputer _computer;
  final Map<BotId, List<FolderNotice>> _notices;
  List<RemovedBot> _removedBots;
  bool _hadBots;
  bool _isComputerAway = false;
  final _settings = <BotId, BotSettings>{};

  /// How many messages wait for each bot that cannot take them now.
  final _queues = <BotId, int>{};
  List<Bot> _bots;
  List<Channel> _channels;
  List<Message> _messages;
  List<BotRequest> _requests;
  List<EndedRequest> _ended = [];
  AwayNotice? _away;
  late List<Device> _devices;
  final _gone = <ClientId>{};
  ({DeviceLinkId id, ClientId by})? _link;
  final _pastLinks = <DeviceLinkId>{};
  int _seq = 1000;
  int _nextId = 1;
  bool _isFull = false;
  bool Function(Command command)? _losesNextReply;
  bool _refusesConnections = false;
  String? _turnsAway;
  bool _isSilent = false;

  Timestamp get _at =>
      stamp(serviceStart.add(Duration(milliseconds: _clock())));
  BigInt get _position => BigInt.from(_seq);

  // Trouble

  /// Ends every open connection, as a network drop would, or as the service does with a reason.
  void dropConnections([String reason = '']) {
    final open = _open.toList();
    _open.clear();
    for (final each in open) {
      each.handlers.closed(reason);
    }
  }

  void refuseConnections({required bool refuse}) =>
      _refusesConnections = refuse;

  /// Takes new connections and closes each at once with [reason], until called with null.
  void turnAway(String? reason) => _turnsAway = reason;

  /// Nothing goes either way, and nobody is told: a network that went quiet.
  void goSilent({required bool silent}) => _isSilent = silent;

  /// The next message or answer, or the next command of a kind, is applied, then the connection
  /// drops before the client hears so.
  void loseNextReply([Type? type]) =>
      _losesNextReply = (command) =>
          type == null ? _isOwners(command) : command.runtimeType == type;

  /// Rejects the next command of a kind, or the next message or answer. Calls add up.
  void refuseNext(
    CommandRejection reason, [
    Type? type,
    FolderProblem? folderProblem,
    BotId? botId,
  ]) => _refusals.add((
    reply: CommandRejected(
      reason: reason,
      folderProblem: folderProblem,
      botId: botId,
    ),
    type: type,
  ));

  /// The commands of a kind wait from now on, as while the computer works.
  void hold(Type type) => _held.add(type);

  /// Those that wait are done and get their answer, and the next ones do not wait. One whose
  /// connection ended is done too, and nobody hears so.
  void letGo() {
    _held.clear();
    final waiting = _waiting;
    _waiting = [];
    for (final (open, envelope) in waiting) {
      _handle(open, envelope);
    }
  }

  /// Those that wait were lost on the way: the service does none of them. The next ones do not wait.
  void loseHeld() {
    _held.clear();
    _waiting = [];
  }

  /// It remembers no command for ever: after this, one that is sent again is a new one.
  void forgetAnswers() {
    _made.clear();
    _applied.clear();
  }

  /// What it answers to a command of another device.
  Reply asks(Command command) => _apply(
    _Open(TransportHandlers(frame: (_) {}, closed: (_) {}))..isGreeted = true,
    CommandId('command-of-another-${_nextId++}'.padRight(22, '0')),
    command,
  );

  /// Sends text to every open connection, as it is.
  void sendText(String text) {
    for (final open in _open) {
      _send(open, text);
    }
  }

  // What happens in the space

  /// An event the service records and every client misses.
  EventEnvelope lose(Event event) {
    _seq += 1 + _nextId++ % 2; // seq may skip numbers
    _record(event);
    return EventEnvelope(seq: _position, at: _at, event: event);
  }

  /// Records an event and sends it with the next `seq`.
  void emit(Event event) {
    final text = jsonEncode(lose(event).toJson());
    for (final open in _open) {
      if (open.isGreeted) _send(open, text);
    }
  }

  /// A whole message, with what it changes in its channel.
  void post(
    ChannelId channelId,
    Author author,
    String text, {
    CommandId? commandId,
  }) {
    final message = Message(
      messageId: MessageId('message-fake-${_nextId++}'),
      channelId: channelId,
      author: author,
      sentAt: _at,
      text: text,
      attachments: const [],
      commandId: commandId,
      state: MessageStateKnown.complete,
    );
    emit(MessageCreated(message: message));
    emit(
      ChannelPreviewChanged(channelId: channelId, preview: previewOf(message)),
    );
    final channel = _channels.firstWhere((c) => c.channelId == channelId);
    if (author is BotAuthor) {
      emit(
        UnreadChanged(
          channelId: channelId,
          unread: channel.unread + 1,
          readUpTo: channel.readUpTo,
        ),
      );
    }
  }

  /// After the newest message that was there when the bot asked.
  void _place(BotRequest request) {
    _places[request.requestId] = RequestPlace(
      after: _messages
          .where(
            (m) =>
                m.channelId == request.channelId &&
                milliseconds(m.sentAt) <= milliseconds(request.openedAt),
          )
          .lastOrNull
          ?.messageId,
    );
  }

  void ask(BotRequest request) {
    _requests = [..._requests, request];
    _place(request);
    emit(BotRequestOpened(request: _summary(request)));
  }

  void resolve(BotRequestId requestId, Resolution resolution) {
    final request = _requests.find((r) => r.requestId == requestId);
    if (request == null) return;
    emit(
      BotRequestResolved(
        requestId: requestId,
        channelId: request.channelId,
        resolution: resolution,
      ),
    );
  }

  /// A device comes in by the open link. Returns its id.
  ClientId letIn(String name) {
    final id = ClientId('client-fake-${_nextId++}');
    emit(
      DevicesChanged(
        devices: [
          ..._devices,
          Device(
            clientId: id,
            name: name,
            addedAt: _at,
            lastSeenAt: _at,
            way: DeviceWayKnown.network,
            noticed: false,
            addedBy: _link?.by,
          ),
        ],
      ),
    );
    _endLink(UsedLink(clientId: id));
    return id;
  }

  void _removeDevice(ClientId id) {
    final gone = _devices.firstWhere((d) => d.clientId == id);
    _gone.add(id);
    emit(
      DevicesChanged(
        devices: [
          for (final d in _devices)
            if (d.clientId != id)
              d.addedBy == id ? _changed(d, addedBy: gone.addedBy) : d,
        ],
      ),
    );
    if (id == thisClient) {
      scheduleMicrotask(() => dropConnections('deviceRemoved'));
    }
  }

  Device _changed(Device d, {required ClientId? addedBy, bool? noticed}) =>
      Device(
        clientId: d.clientId,
        name: d.name,
        addedAt: d.addedAt,
        lastSeenAt: d.lastSeenAt,
        way: d.way,
        noticed: noticed ?? d.noticed,
        addedBy: addedBy,
      );

  void _endLink(DeviceLinkEnding ending) {
    final link = _link;
    if (link == null) return;
    _link = null;
    _pastLinks.add(link.id);
    emit(DeviceLinkEnded(linkId: link.id, ending: ending));
  }

  // What the service saw

  List<C> received<C extends Command>() => [
    for (final CommandEnvelope(:command) in commands)
      if (command is C) command,
  ];
  int receivedCount(CommandId id) =>
      commands.where((c) => c.commandId == id).length;
  bool applied(CommandId id) => _applied.contains(id);

  /// The text of every message in a channel.
  List<String> texts(ChannelId id) => [
    for (final m in _messages)
      if (m.channelId == id) m.text,
  ];

  // Connections

  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) async {
    await null;
    if (_refusesConnections) throw StateError('connection refused');
    final open = _Open(handlers);
    _open.add(open);
    if (_turnsAway case final reason?) _end(open, reason);
    return _FakeConnection(
      (text) => scheduleMicrotask(() {
        if (_open.contains(open) && !_isSilent) _receive(open, text);
      }),
      () => _open.remove(open),
    );
  }

  void _send(_Open open, String text) => scheduleMicrotask(() {
    if (_open.contains(open) && !_isSilent) open.handlers.frame(text);
  });

  void _end(_Open open, String reason) => scheduleMicrotask(() {
    if (_open.remove(open)) open.handlers.closed(reason);
  });

  void _receive(_Open open, String text) {
    final CommandEnvelope envelope;
    try {
      envelope = CommandEnvelope.fromText(text);
    } on ContractDecodeError {
      _end(open, CloseReasonKnown.undecodableFrame.wire);
      return;
    }
    commands.add(envelope);
    if (_held.contains(envelope.command.runtimeType)) {
      _waiting = [..._waiting, (open, envelope)];
    } else {
      _handle(open, envelope);
    }
  }

  bool _isOwners(Command command) =>
      command is PostMessage || command is AnswerBotRequest;

  void _handle(_Open open, CommandEnvelope envelope) {
    final CommandEnvelope(:commandId, :command) = envelope;
    final reply = _answer(open, commandId, command);
    if (_losesNextReply?.call(command) ?? false) {
      _losesNextReply = null;
      _end(open, '');
      return;
    }
    _send(
      open,
      jsonEncode(
        ReplyEnvelope(commandId: commandId, at: _at, reply: reply).toJson(),
      ),
    );
    if (reply case CommandRejected(
      reason: CommandRejectionKnown.unsupportedVersion,
    )) {
      _end(open, CloseReasonKnown.unsupportedVersion.wire);
    }
  }

  Reply _answer(_Open open, CommandId id, Command command) {
    if (id.value.length < _commandIdMin) {
      return _rejected(CommandRejectionKnown.invalid);
    }
    if (command is! Hello && !open.isGreeted) {
      return _rejected(CommandRejectionKnown.helloFirst);
    }
    if (_applied.contains(id)) {
      return const CommandAccepted(alreadyApplied: true);
    }
    if (_tooFull[id] case final reason?) return _rejected(reason);
    if (_made[id] case final reply?) return reply;
    final at = _refusals.indexWhere(
      (r) =>
          r.type == null ? _isOwners(command) : command.runtimeType == r.type,
    );
    if (at >= 0) return _refusals.removeAt(at).reply;
    final reply = _apply(open, id, command);
    if (command is MakeBot || command is MakeChannel) _made[id] = reply;
    if (command is! CommandPing &&
        (reply is CommandAccepted ||
            reply is DevicesRemoved ||
            reply is DeviceLinkMade)) {
      _applied.add(id);
    }
    return reply;
  }

  Reply _apply(_Open open, CommandId id, Command command) {
    switch (command) {
      case Hello(:final contractVersion):
        if (contractVersion < _oldestVersion) {
          return _rejected(CommandRejectionKnown.unsupportedVersion);
        }
        open.isGreeted = true;
        return Welcome(
          contractVersion: version,
          oldestContractVersion: _oldestVersion,
          clientId: clientId,
        );
      case CommandPing() when version >= 3:
        return _accepted;
      case CommandReadState():
        final state = StateRead(
          position: _position,
          space: const SpaceProfile(name: 'Lume'),
          owner: owner,
          bots: _bots,
          channels: _channels,
          requests: _requests.map(_summary).toList(),
          away: _away,
          spaceFull: version >= 3 ? _isFull : null,
          devices: version >= 4 ? _devices : null,
          openLinkId: version >= 4 ? _link?.id : null,
        );
        return version >= 5 ? _stateOf5(state) : state;
      case ReadMessages(:final channelId, :final before):
        final all = [
          for (final m in _messages)
            if (m.channelId == channelId) m,
        ];
        final end = before == null
            ? all.length
            : all.indexWhere((m) => m.messageId == before);
        if (end < 0) return _rejected(CommandRejectionKnown.notFound);
        final start = max(0, end - pageSize);
        final messages = all.sublist(start, end);
        final faces = [
          for (final bot in _removedBots)
            if (messages.any(
              (m) => switch (m.author) {
                BotAuthor(:final botId) => botId == bot.botId,
                _ => false,
              },
            ))
              _face(bot),
        ];
        return MessagesRead(
          position: _position,
          channelId: channelId,
          messages: messages,
          hasOlder: start > 0,
          removedBots: version >= 5 && faces.isNotEmpty ? faces : null,
        );
      case ReadEndedRequests(:final channelId, :final before) when version >= 3:
        final all = [
          for (final e in _ended)
            if (e.request.channelId == channelId) e,
        ];
        final end = before == null
            ? all.length
            : all.indexWhere((e) => e.request.requestId == before);
        if (end < 0) return _rejected(CommandRejectionKnown.notFound);
        final start = max(0, end - endedPageSize);
        return EndedRequestsRead(
          position: _position,
          channelId: channelId,
          requests: all.sublist(start, end),
          hasOlder: start > 0,
        );
      case ReadRequest(:final requestId):
        final request = _requests.find((r) => r.requestId == requestId);
        if (request == null) return _notOpen(requestId);
        final token = ApprovalToken(
          'token-of-one-read-${'${_nextId++}'.padLeft(8, '0')}',
        );
        _tokens[token] = requestId;
        return RequestRead(request: request, approvalToken: token);
      case PostMessage(:final channelId, :final text):
        if (isBlank(text)) return _rejected(CommandRejectionKnown.invalid);
        if (_isFull) {
          _tooFull[id] = CommandRejectionKnown.spaceFull;
          return _rejected(CommandRejectionKnown.spaceFull);
        }
        final channel = _channels.firstWhere((c) => c.channelId == channelId);
        final waiting = channel.botIds.where(_waits).toList();
        if (waiting.any((bot) => (_queues[bot] ?? 0) >= waitingMax)) {
          _tooFull[id] = CommandRejectionKnown.waitingFull;
          return _rejected(CommandRejectionKnown.waitingFull);
        }
        for (final bot in waiting) {
          _queues[bot] = (_queues[bot] ?? 0) + 1;
        }
        post(
          channelId,
          const PersonAuthor(personId: owner),
          text,
          commandId: id,
        );
        return _accepted;
      case MarkRead(:final channelId, :final upTo):
        final after = _messages
            .where((m) => m.channelId == channelId)
            .skipWhile((m) => m.messageId != upTo)
            .skip(1);
        emit(
          UnreadChanged(
            channelId: channelId,
            unread: after.where((m) => m.author is BotAuthor).length,
            readUpTo: upTo,
          ),
        );
        return _accepted;
      case AnswerBotRequest(:final requestId, :final reply):
        return _answerRequest(requestId, reply);
      case DismissAway(:final since):
        emit(AwayDismissed(since: since));
        return _accepted;
      case RemoveDevice() ||
              NoticeDevice() ||
              CommandMakeDeviceLink() ||
              EndDeviceLink()
          when version >= 4:
        return _onDevices(command);
      default:
        return version >= 5
            ? _applyOf5(id, command)
            : _rejected(CommandRejectionKnown.unknownCommand);
    }
  }

  Reply _onDevices(Command command) {
    switch (command) {
      case RemoveDevice(:final clientId):
        if (_gone.contains(clientId)) {
          return const CommandAccepted(alreadyApplied: true);
        }
        _removeDevice(clientId);
        return DevicesRemoved(clientIds: [clientId]);
      case NoticeDevice(:final clientId):
        emit(
          DevicesChanged(
            devices: [
              for (final d in _devices)
                d.clientId == clientId
                    ? _changed(d, addedBy: d.addedBy, noticed: true)
                    : d,
            ],
          ),
        );
        return _accepted;
      case EndDeviceLink(:final linkId):
        if (_pastLinks.contains(linkId)) {
          return const CommandAccepted(alreadyApplied: true);
        }
        if (_link?.id != linkId) {
          return _rejected(CommandRejectionKnown.notFound);
        }
        _endLink(const DeviceLinkEndingCancelled());
        return _accepted;
      default:
        _endLink(const DeviceLinkEndingReplaced());
        final link = (id: DeviceLinkId('link-fake-$_nextId'), by: thisClient);
        _link = link;
        _schedule(() {
          if (_link?.id == link.id) _endLink(const DeviceLinkEndingExpired());
        }, linkLastsMs);
        return DeviceLinkMade(
          linkId: link.id,
          code: DeviceLinkCode('fakeLinkOfThis${_nextId++}'.padRight(22, '0')),
          endsAt: stamp(
            serviceStart.add(Duration(milliseconds: _clock() + linkLastsMs)),
          ),
        );
    }
  }

  Reply _notOpen(BotRequestId id) => _rejected(
    _ended.any((e) => e.request.requestId == id)
        ? CommandRejectionKnown.requestEnded
        : CommandRejectionKnown.notFound,
  );

  Reply _answerRequest(BotRequestId requestId, RequestReply reply) {
    final request = _requests.find((r) => r.requestId == requestId);
    if (request == null) return _notOpen(requestId);
    final (answer, token) = switch (reply) {
      OnceApproval(:final approvalToken) => (
        RequestAnswerKnown.approveOnce,
        approvalToken,
      ),
      SessionApproval(:final approvalToken) => (
        RequestAnswerKnown.approveForSession,
        approvalToken,
      ),
      Replies(:final approvalToken) => (
        RequestAnswerKnown.reply,
        approvalToken,
      ),
      RequestReplyDeny() => (RequestAnswerKnown.deny, null),
      DenialNote() => (RequestAnswerKnown.denyWithNote, null),
      RequestReplyCancelTask() => (RequestAnswerKnown.cancelTask, null),
      RequestReplyDismiss() => (RequestAnswerKnown.dismiss, null),
      RequestReplyUnknown() => throw StateError('no such answer'),
    };
    final offered = {
      for (final a in request.approvals) a.toJson(),
      for (final r in request.refusals) r.toJson(),
    };
    if (!offered.contains(answer.toJson())) {
      return _rejected(CommandRejectionKnown.notOffered);
    }
    if (token != null && _tokens[token] != requestId) {
      return _rejected(CommandRejectionKnown.notShown);
    }
    resolve(requestId, ClientAnswer(clientId: thisClient, answer: answer));
    return _accepted;
  }

  RequestSummary _summary(BotRequest r) => RequestSummary(
    requestId: r.requestId,
    botId: r.botId,
    channelId: r.channelId,
    openedAt: r.openedAt,
    title: r.title,
    summary: r.summary,
    place: version >= 3 ? _places[r.requestId] : null,
  );

  // The space

  void _record(Event event) {
    void onMessage(MessageId id, Message Function(Message m) change) =>
        _messages = [
          for (final m in _messages) m.messageId == id ? change(m) : m,
        ];
    void onChannel(ChannelId id, Channel Function(Channel c) change) =>
        _channels = [
          for (final c in _channels) c.channelId == id ? change(c) : c,
        ];
    switch (event) {
      case MessageCreated(:final message):
        _messages = [..._messages, message];
      case MessageAppended(:final messageId, :final text):
        onMessage(messageId, (m) => m.changed(text: m.text + text));
      case MessageFinished(:final messageId):
        onMessage(
          messageId,
          (m) => m.changed(state: MessageStateKnown.complete),
        );
      case ChannelPreviewChanged(:final channelId, :final preview):
        onChannel(channelId, (c) => _withPreview(c, preview));
      case UnreadChanged(:final channelId, :final unread, :final readUpTo):
        onChannel(
          channelId,
          (c) => Channel(
            channelId: c.channelId,
            name: c.name,
            botIds: c.botIds,
            unread: unread,
            readUpTo: readUpTo,
            lastMessage: c.lastMessage,
          ),
        );
      case BotRequestResolved(:final requestId, :final resolution):
        final request = _requests.firstWhere((r) => r.requestId == requestId);
        _requests = [
          for (final r in _requests)
            if (r.requestId != requestId) r,
        ];
        _ended = sortedBy([
          ..._ended,
          EndedRequest(request: _summary(request), resolution: resolution),
        ], (a, b) => _openedAt(a).compareTo(_openedAt(b)));
      case SpaceFullChanged(:final full):
        _isFull = full;
      case AwayDismissed():
        final away = _away;
        _away = away == null
            ? null
            : AwayNotice(
                since: away.since,
                counts: away.counts,
                dismissed: true,
              );
      case DevicesChanged(:final devices):
        _devices = devices;
      default:
        _recordOf5(event);
    }
  }
}

int _openedAt(EndedRequest e) => milliseconds(e.request.openedAt);

Channel _withPreview(Channel c, MessagePreview? preview) => Channel(
  channelId: c.channelId,
  name: c.name,
  botIds: c.botIds,
  unread: c.unread,
  readUpTo: c.readUpTo,
  lastMessage: preview,
);

MessagePreview previewOf(Message m) => MessagePreview(
  messageId: m.messageId,
  author: m.author,
  sentAt: m.sentAt,
  text: String.fromCharCodes(m.text.runes.take(200)),
);

const _accepted = CommandAccepted(alreadyApplied: false);
Reply _rejected(CommandRejection reason) => CommandRejected(reason: reason);

final class _FakeConnection implements Connection {
  _FakeConnection(this._send, this._close);
  final void Function(String text) _send;
  final void Function() _close;
  @override
  void send(String text) => _send(text);
  @override
  void close() => _close();
}

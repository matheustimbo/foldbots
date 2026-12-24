// What the stand-in service does of version 5: bots made, changed, paused and removed, their
// folders and notices, and channels. The port of those parts of apps/web/mock/service.ts.
part of 'service.dart';

/// The one space there is.
const theSpace = SpaceId('space-lume');

/// The removed bots a state tells of, and the notices or bots in a page of older ones: fewer than
/// the contract's most, so a test reaches the second page.
const _removedInState = 2;
const _removedInPage = 2;

/// The most messages that wait for a bot that is paused or out of reach (the contract's).
const waitingMax = 256;

/// All of version 5 that has to do with a bot.
const botAbilities = <Ability>[
  AbilityKnown.makeBots,
  AbilityKnown.existingFolders,
  AbilityKnown.editBots,
  AbilityKnown.changeFolder,
  AbilityKnown.pauseBots,
  AbilityKnown.removeBots,
];

/// What a service of version 5 starts with besides.
final class Five {
  const Five({
    this.abilities = const [
      AbilityKnown.makeBots,
      AbilityKnown.existingFolders,
    ],
    this.folders = const {},
    this.moreFolders = const [],
    this.notices = const {},
    this.removedBots = const [],
    this.hadBots,
  });
  final List<Ability> abilities;

  /// Where each bot works.
  final Map<BotId, String> folders;

  /// Folders of the computer besides the example's.
  final List<String> moreFolders;

  /// The notices of each bot that were not dismissed, oldest first. How many wait behind each is
  /// counted by the service.
  final Map<BotId, List<FolderNotice>> notices;

  /// The one removed first first.
  final List<RemovedBot> removedBots;

  /// Without it, whether there is a bot now.
  final bool? hadBots;
}

/// [bot] with other fields. Null takes one away.
Bot botWith(Bot bot, Map<String, Object?> over) => Bot.fromJson(
  {...bot.toJson(), ...over}..removeWhere((_, value) => value == null),
);
Channel channelWith(Channel channel, Map<String, Object?> over) =>
    Channel.fromJson({...channel.toJson(), ...over});

extension Version5 on FakeService {
  Bot? _bot(BotId id) => _bots.find((b) => b.botId == id);
  Channel _talkOf(BotId id) =>
      _channels.firstWhere((c) => c.name == null && c.botIds.contains(id));
  bool _offers(AbilityKnown ability) => _abilities.contains(ability);

  // Trouble

  /// It does other things from the next state read on, as one that started again.
  void offer(List<Ability> abilities) => _abilities = abilities;

  /// The computer the bots run on no longer answers the service, or does again.
  void loseComputer({required bool away}) {
    _isComputerAway = away;
    emit(
      ComputerChanged(
        computer: away
            ? ComputerStateKnown.unreachable
            : ComputerStateKnown.reachable,
      ),
    );
    if (!away) _queues.clear();
  }

  // The bots, as the owner or another device of theirs changes them

  /// The bot leaves the space, and its conversation stays to be read.
  void removeBot(BotId id) {
    final bot = _bot(id)!;
    final talk = _talkOf(id);
    _computer.leave(id);
    _stop((botId, _) => botId == id);
    _removedBots = [
      ..._removedBots,
      RemovedBot(
        botId: id,
        name: bot.name,
        job: bot.job,
        look: bot.look,
        spaceId: theSpace,
        channelId: talk.channelId,
        removedAt: _at,
        lastMessage: talk.lastMessage,
      ),
    ];
    final left = _channels.where((c) => c.name != null).toList();
    emit(BotRemoved(bot: _removed(_removedBots.last)));
    for (final channel in left) {
      if (!channel.botIds.contains(id)) continue;
      final rest = [
        for (final botId in channel.botIds)
          if (botId != id) botId.value,
      ];
      emit(ChannelChanged(channel: channelWith(channel, {'botIds': rest})));
    }
  }

  void setPaused(BotId id, {required bool paused}) {
    if (paused) _stop((botId, _) => botId == id);
    _change(id, {
      'paused': paused,
      'activity': (paused ? BotActivityKnown.paused : BotActivityKnown.idle)
          .toJson(),
    });
  }

  /// The bot's folder is gone, or back at the same place.
  void loseFolder(BotId id, {bool gone = true}) {
    gone ? _computer.loseFolder(id) : _computer.returnFolder(id);
    _change(id, {'trouble': gone ? BotTroubleKnown.folderGone.toJson() : null});
  }

  /// As many messages wait for the bot.
  void fillQueue(BotId id, int waiting) => _queues[id] = waiting;

  /// A bot begins a message, and writes no more of it.
  void begin(ChannelId channelId, BotId id) => emit(
    MessageCreated(
      message: Message(
        messageId: MessageId('message-fake-${_nextId++}'),
        channelId: channelId,
        author: BotAuthor(botId: id),
        sentAt: _at,
        text: '',
        attachments: const [],
        state: MessageStateKnown.writing,
      ),
    ),
  );

  void _change(BotId id, Map<String, Object?> over) {
    final bot = botWith(_bot(id)!, over);
    emit(BotChanged(bot: _told(bot)));
    if (!_waits(id)) _queues.remove(id);
  }

  /// What these bots were doing ends: what they asked, and what they were writing.
  void _stop(bool Function(BotId botId, ChannelId channelId) stops) {
    for (final request in [..._requests]) {
      if (stops(request.botId, request.channelId)) {
        resolve(request.requestId, const ResolutionTaskCancelled());
      }
    }
    for (final Message(:messageId, :channelId, :author, :text, :state) in [
      ..._messages,
    ]) {
      if (state == MessageStateKnown.writing &&
          author is BotAuthor &&
          stops(author.botId, channelId)) {
        emit(
          MessageFailed(
            messageId: messageId,
            channelId: channelId,
            length: codePoints(text),
            reason: FailureReasonKnown.stopped,
          ),
        );
      }
    }
  }

  /// The bot takes no message now, and what it is sent waits.
  bool _waits(BotId id) {
    final bot = _bot(id);
    return _isComputerAway || bot?.paused == true || bot?.trouble != null;
  }

  // What it tells

  /// The bot as the wire has it.
  Bot _told(Bot bot) => version < 5
      ? bot
      : botWith(bot, {
          'spaceId': theSpace.value,
          'folderNotice': _noticeOf(bot.botId)?.toJson(),
        });

  RemovedBot _removed(RemovedBot bot) => RemovedBot(
    botId: bot.botId,
    name: bot.name,
    job: bot.job,
    look: bot.look,
    spaceId: bot.spaceId,
    channelId: bot.channelId,
    removedAt: bot.removedAt,
    lastMessage: bot.lastMessage,
    folderNotice: _noticeOf(bot.botId),
  );

  List<FolderNotice> _noticesOf(BotId id) {
    final all = _notices[id] ?? const [];
    return [
      for (final (i, n) in all.indexed)
        FolderNotice(
          noticeId: n.noticeId,
          clientId: n.clientId,
          deviceName: n.deviceName,
          folderName: n.folderName,
          at: n.at,
          waiting: all.length - 1 - i,
        ),
    ];
  }

  FolderNotice? _noticeOf(BotId id) => _noticesOf(id).firstOrNull;

  /// The notices of the bots removed before those that a state tells of.
  List<RemovedBotNotice> get _olderNotices => [
    for (final bot in _removedBots.take(
      max(0, _removedBots.length - _removedInState),
    ))
      if (_noticeOf(bot.botId) case final notice?)
        RemovedBotNotice(bot: _face(bot), notice: notice),
  ];

  BotFace _face(RemovedBot bot) =>
      BotFace(botId: bot.botId, name: bot.name, job: bot.job, look: bot.look);

  List<T> _last<T>(List<T> all, int count) =>
      all.sublist(max(0, all.length - count));

  StateRead _stateOf5(StateRead state) {
    final older = _olderNotices;
    return StateRead(
      position: state.position,
      space: state.space,
      owner: state.owner,
      bots: state.bots.map(_told).toList(),
      channels: state.channels,
      requests: state.requests,
      away: state.away,
      spaceFull: state.spaceFull,
      devices: state.devices,
      openLinkId: state.openLinkId,
      spaces: const [Space(spaceId: theSpace, name: 'Lume')],
      removedBots: _last(_removedBots, _removedInState).map(_removed).toList(),
      olderRemovedBots: _removedBots.length > _removedInState,
      removedBotNotices: _last(older, _removedInPage),
      olderRemovedBotNotices: older.length > _removedInPage,
      hadBots: _hadBots,
      computer: _isComputerAway
          ? ComputerStateKnown.unreachable
          : ComputerStateKnown.reachable,
      abilities: _abilities,
      update: version >= 6 ? updater?.update : null,
    );
  }

  // The commands

  /// The items before [before], a page of them, or null when it is none of them.
  ({List<T> items, bool hasOlder})? _page<T>(
    List<T> all,
    BotId? before,
    BotId Function(T item) idOf,
  ) {
    final end = before == null
        ? all.length
        : all.indexWhere((item) => idOf(item) == before);
    if (end < 0) return null;
    final start = max(0, end - _removedInPage);
    return (items: all.sublist(start, end), hasOlder: start > 0);
  }

  Reply _applyOf5(CommandId id, Command command) {
    if (version >= 6) {
      if (command is! DismissUpdateNotice && !_offers(AbilityKnown.updates)) {
        if (command
            case CommandLookForUpdate() || StartUpdate() || LeaveUpdate()) {
          return _rejected(CommandRejectionKnown.notOffered);
        }
      }
      if (updater?.answer(command) case final reply?) return reply;
    }
    final notFound = _rejected(CommandRejectionKnown.notFound);
    final notOffered = _rejected(CommandRejectionKnown.notOffered);
    bool isBot(BotId botId) =>
        _bot(botId) != null || _removedBots.any((b) => b.botId == botId);
    switch (command) {
      case NoticeBots(:final notices):
        return notices.every((n) => isBot(n.botId))
            ? _dismiss(notices)
            : notFound;
      case ReadFolderNotices(:final botId):
        return isBot(botId)
            ? FolderNoticesRead(botId: botId, notices: _noticesOf(botId))
            : notFound;
      case ReadRemovedBotNotices(:final before):
        final page = _page(_olderNotices, before, (n) => n.bot.botId);
        return page == null
            ? notFound
            : RemovedBotNoticesRead(
                position: _position,
                notices: page.items,
                hasOlder: page.hasOlder,
              );
      case ReadRemovedBots(:final before):
        if (!_offers(AbilityKnown.removeBots)) return notOffered;
        final page = _page(_removedBots, before, (b) => b.botId);
        return page == null
            ? notFound
            : RemovedBotsRead(
                position: _position,
                removedBots: page.items.map(_removed).toList(),
                hasOlder: page.hasOlder,
              );
      case MakeBot():
        return _offers(AbilityKnown.makeBots) ? _makeBot(command) : notOffered;
      case ReadFolders(:final path, :final after):
        if (!_offers(AbilityKnown.makeBots)) return notOffered;
        return _isComputerAway
            ? _rejected(CommandRejectionKnown.computerUnreachable)
            : _computer.read(path, after);
      case ReadBotSettings(:final botId):
        if (!_offers(AbilityKnown.makeBots)) return notOffered;
        final bot = _bot(botId);
        if (bot == null) return notFound;
        if (bot.madeInFile == true) {
          return _rejected(CommandRejectionKnown.madeInFile);
        }
        return BotSettingsRead(botId: botId, settings: _settingsOf(bot));
      case EditBot():
        return _editBot(command);
      case PauseBot(:final botId):
        return _pause(botId, paused: true);
      case ResumeBot(:final botId):
        return _pause(botId, paused: false);
      case RemoveBot(:final botId):
        if (!_offers(AbilityKnown.removeBots)) return notOffered;
        if (_bot(botId) == null) return notFound;
        if (_isComputerAway) {
          return _rejected(CommandRejectionKnown.computerUnreachable);
        }
        removeBot(botId);
        return _accepted;
      case MakeChannel(:final spaceId, :final name, :final botIds):
        if (!_offers(AbilityKnown.channels)) return notOffered;
        final wrong = spaceId == theSpace
            ? _wrongChannel(null, name, botIds)
            : CommandRejectionKnown.notFound;
        if (wrong != null) return _rejected(wrong);
        final channelId = ChannelId('channel-fake-${_nextId++}');
        emit(
          ChannelChanged(
            channel: Channel(
              channelId: channelId,
              name: name,
              botIds: botIds,
              unread: 0,
              readUpTo: null,
              lastMessage: null,
              spaceId: theSpace,
            ),
          ),
        );
        return ChannelMade(channelId: channelId);
      case EditChannel(:final channelId) || RemoveChannel(:final channelId):
        if (!_offers(AbilityKnown.channels)) return notOffered;
        final channel = _channels.find((c) => c.channelId == channelId);
        if (channel == null) return notFound;
        if (channel.name == null) {
          return _rejected(CommandRejectionKnown.invalid);
        }
        if (command is EditChannel) return _editChannel(channel, command);
        _stop((_, at) => at == channelId);
        emit(ChannelRemoved(channelId: channelId));
        return _accepted;
      default:
        return _rejected(CommandRejectionKnown.unknownCommand);
    }
  }

  Reply _dismiss(List<SeenNotice> notices) {
    final shown = [
      for (final n in notices)
        if (_noticeOf(n.botId)?.noticeId == n.noticeId) n,
    ];
    if (shown.any((n) => _noticeOf(n.botId)?.clientId == thisClient)) {
      return _rejected(CommandRejectionKnown.invalid);
    }
    for (final SeenNotice(:botId) in shown) {
      _notices[botId] = _notices[botId]!.sublist(1);
      final bot = _bot(botId);
      final gone = _removedBots.find((b) => b.botId == botId);
      emit(
        bot != null
            ? BotChanged(bot: _told(bot))
            : BotRemoved(bot: _removed(gone!)),
      );
    }
    return CommandAccepted(alreadyApplied: shown.isEmpty);
  }

  BotSettings _settingsOf(Bot bot) =>
      _settings[bot.botId] ??
      BotSettings(
        folder: _computer.folderOf(bot.botId) ?? const FolderPath('FoldBots/x'),
        strength: StrengthKnown.strongest,
        acts: ActsKnown.directly,
        publishes: PublishesKnown.asksToSend,
      );

  Reply? _nameTaken(String name, [BotId? own]) {
    final holder = _bots.find((b) => b.botId != own && sameName(b.name, name));
    if (holder != null) {
      return CommandRejected(
        reason: CommandRejectionKnown.nameTaken,
        botId: holder.botId,
      );
    }
    final names = ['Lume', for (final c in _channels) ?c.name];
    return names.any((n) => sameName(n, name))
        ? _rejected(CommandRejectionKnown.nameTaken)
        : null;
  }

  Reply _makeBot(MakeBot command) {
    final MakeBot(:name, :job, :look, :folder, :role) = command;
    final taken = _nameTaken(name);
    if (taken != null) return taken;
    if (_isComputerAway) {
      return _rejected(CommandRejectionKnown.computerUnreachable);
    }
    final (:path, :refused) = _computer.place(folder);
    if (path == null) return refused!;
    final botId = BotId('bot-fake-${_nextId++}');
    final channelId = ChannelId('channel-${botId.value}');
    _computer.settle(botId, path);
    _settings[botId] = BotSettings(
      folder: path,
      acts: command.acts,
      publishes: command.publishes,
      strength: command.strength,
    );
    final bot = Bot(
      botId: botId,
      name: name,
      job: job,
      role: role ?? job,
      look: look,
      pinned: false,
      activity: BotActivityKnown.idle,
    );
    emit(BotChanged(bot: _told(bot)));
    emit(
      ChannelChanged(
        channel: Channel(
          channelId: channelId,
          name: null,
          botIds: [botId],
          unread: 0,
          readUpTo: null,
          lastMessage: null,
          spaceId: theSpace,
        ),
      ),
    );
    return BotMade(botId: botId, channelId: channelId, folder: path);
  }

  /// All of it or none.
  Reply _editBot(EditBot command) {
    final EditBot(:botId, :name, :folder, :acts, :publishes, :strength) =
        command;
    if (!_offers(AbilityKnown.editBots) ||
        (folder != null && !_offers(AbilityKnown.changeFolder))) {
      return _rejected(CommandRejectionKnown.notOffered);
    }
    final bot = _bot(botId);
    if (bot == null) return _rejected(CommandRejectionKnown.notFound);
    if (isAtWork(bot) && (folder != null || acts != null || strength != null)) {
      return _rejected(CommandRejectionKnown.botWorking);
    }
    final taken = name == null ? null : _nameTaken(name, botId);
    if (taken != null) return taken;
    if (_isComputerAway && (folder != null || publishes != null)) {
      return _rejected(CommandRejectionKnown.computerUnreachable);
    }
    final now = _settingsOf(bot);
    var path = now.folder;
    if (folder != null) {
      final placed = _computer.place(folder);
      if (placed.path == null) return placed.refused!;
      path = placed.path!;
      _computer.settle(botId, path);
    }
    _settings[botId] = BotSettings(
      folder: path,
      acts: acts ?? now.acts,
      publishes: publishes ?? now.publishes,
      strength: strength ?? now.strength,
    );
    _change(botId, {
      'name': ?name,
      'job': ?command.job,
      'look': ?command.look?.toJson(),
      if (folder != null) 'trouble': null,
    });
    return _accepted;
  }

  Reply _pause(BotId id, {required bool paused}) {
    if (!_offers(AbilityKnown.pauseBots)) {
      return _rejected(CommandRejectionKnown.notOffered);
    }
    final bot = _bot(id);
    if (bot == null) return _rejected(CommandRejectionKnown.notFound);
    if ((bot.paused == true) == paused) {
      return const CommandAccepted(alreadyApplied: true);
    }
    setPaused(id, paused: paused);
    return _accepted;
  }

  Reply _editChannel(Channel channel, EditChannel command) {
    final EditChannel(:name, :botIds) = command;
    final wrong = name == null && botIds == null
        ? CommandRejectionKnown.invalid
        : _wrongChannel(channel, name, botIds);
    if (wrong != null) return _rejected(wrong);
    emit(
      ChannelChanged(
        channel: channelWith(channel, {
          'name': ?name,
          if (botIds != null) 'botIds': [for (final id in botIds) id.value],
        }),
      ),
    );
    return _accepted;
  }

  CommandRejection? _wrongChannel(
    Channel? channel,
    String? name,
    List<BotId>? botIds,
  ) {
    if (name != null && isBlank(name)) return CommandRejectionKnown.invalid;
    if (botIds != null) {
      if (botIds.length < channelBotsMin ||
          botIds.toSet().length < botIds.length) {
        return CommandRejectionKnown.invalid;
      }
      if (botIds.any((id) => _bot(id) == null)) {
        return CommandRejectionKnown.notFound;
      }
    }
    final isTaken = _channels.any(
      (c) =>
          c.channelId != channel?.channelId &&
          c.name != null &&
          name != null &&
          sameName(c.name!, name),
    );
    return isTaken ? CommandRejectionKnown.nameTaken : null;
  }

  /// What version 5 changes in what the service holds.
  void _recordOf5(Event event) {
    List<T> put<T>(List<T> all, T item, bool Function(T other) isSame) =>
        all.any(isSame)
        ? [for (final other in all) isSame(other) ? item : other]
        : [...all, item];
    switch (event) {
      case BotChanged(:final bot):
        _hadBots = true;
        _bots = put(_bots, bot, (b) => b.botId == bot.botId);
      case BotActivityChanged(:final botId, :final activity):
        _bots = [
          for (final b in _bots)
            b.botId == botId ? botWith(b, {'activity': activity.toJson()}) : b,
        ];
      case BotRemoved(:final bot):
        _bots = [
          for (final b in _bots)
            if (b.botId != bot.botId) b,
        ];
        _channels = [
          for (final c in _channels)
            if (c.channelId != bot.channelId) c,
        ];
      case ChannelChanged(:final channel):
        _channels = put(
          _channels,
          channel,
          (c) => c.channelId == channel.channelId,
        );
      case ChannelRemoved(:final channelId):
        _channels = [
          for (final c in _channels)
            if (c.channelId != channelId) c,
        ];
        _messages = [
          for (final m in _messages)
            if (m.channelId != channelId) m,
        ];
      case MessageFailed(:final messageId):
        _messages = [
          for (final m in _messages)
            m.messageId == messageId
                ? m.changed(state: MessageStateKnown.failed)
                : m,
        ];
      default:
    }
  }
}

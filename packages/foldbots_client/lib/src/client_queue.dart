part of 'client.dart';

extension _Queue on FoldClient {
  bool _reading(bool Function(Command command) isIt) =>
      _state.pending.values.any(isIt);

  /// Makes commands: several are the parts of one text, in order.
  List<CommandId> _make(List<Command> commands) {
    final envelopes = [
      for (final command in commands)
        CommandEnvelope(commandId: _newCommandId(), command: command),
    ];
    var state = _state;
    for (final envelope in envelopes) {
      state = sent(state, envelope, envelopes.first.commandId);
    }
    for (final envelope in envelopes) {
      final text = jsonEncode(envelope.toJson());
      try {
        // The service would close the connection over a frame it cannot decode.
        CommandEnvelope.fromText(text);
        _texts[envelope.commandId] = text;
      } on ContractDecodeError {
        state = refused(
          state,
          envelope.commandId,
          const Failed(Rejected(CommandRejectionKnown.invalid)),
        );
      }
    }
    _set(state, byOwner: true); // no read makes a bot or a channel
    envelopes.forEach(_tell);
    _pump();
    return [for (final envelope in envelopes) envelope.commandId];
  }

  void _tell(CommandEnvelope envelope) => _made?.call(envelope);

  /// Sends what may be sent now, and asks for what the screen needs.
  void _pump() {
    final connection = _connection;
    if (connection == null) return;
    if (_isLive) _want();
    final posting = <ChannelId>{};
    for (final MapEntry(key: commandId, value: command)
        in _state.pending.entries.toList()) {
      if (!identical(_connection, connection)) return; // sending can end it
      // One at a time per channel, in the order written, so a busy answer reorders nothing. A part
      // of a text that stops takes the parts after it out of the queue (`refused`), and `retry` puts
      // them back in order. A text written after one that stopped does not wait for it.
      if (command is PostMessage && !posting.add(command.channelId)) continue;
      if (_inFlight.containsKey(commandId) ||
          _waiting.containsKey(commandId) ||
          _unclaimed.contains(commandId) ||
          !_isReady(command)) {
        continue;
      }
      final text = _texts[commandId];
      if (text == null) continue;
      _inFlight[commandId] = _unanswered();
      connection.send(text);
    }
  }

  bool _isReady(Command command) => switch (command) {
    Hello() => true,
    CommandReadState() || CommandPing() => _welcomed,
    _ => _isLive,
  };

  /// Makes the reads and marks that the state and the screen call for, each once.
  void _want() {
    final commands = _state.pending.values.toList();
    final wanted = <Command>[];
    if (_state.owed.state) {
      // A state read answers every other loss too: nothing else is read before it.
      if (!commands.any((c) => c is CommandReadState) && _mayReread()) {
        wanted.add(const CommandReadState());
      }
    } else {
      wanted
        ..addAll(_pagesWanted(commands))
        ..addAll(_endedWanted(commands))
        ..addAll(_filesWanted(commands))
        ..addAll(_requestsWanted(commands))
        ..addAll(_botsWanted(commands))
        ..addAll(_tasksWanted(commands))
        ..addAll(_routinesWanted(commands))
        ..addAll(_updatesWanted());
    }
    for (final MapEntry(key: channelId, value: upTo)
        in _toMark.entries.toList()) {
      if (commands.any((c) => c is MarkRead && c.channelId == channelId)) {
        continue;
      }
      _toMark.remove(channelId);
      _marked[channelId] = upTo;
      wanted.add(MarkRead(channelId: channelId, upTo: upTo));
    }
    for (final command in wanted) {
      final envelope = CommandEnvelope(
        commandId: _newCommandId(),
        command: command,
      );
      _texts[envelope.commandId] = jsonEncode(envelope.toJson());
      _set(sent(_state, envelope));
      _tell(envelope);
    }
  }

  Iterable<Command> _pagesWanted(List<Command> commands) sync* {
    for (final channelId in _shownChannels.keys) {
      final reads = [
        for (final c in commands)
          if (c is ReadMessages && c.channelId == channelId) c,
      ];
      // An older page on its way holds back another older one, not the newest.
      if (reads.any((c) => c.before == null) ||
          _state.pageRefusals.containsKey(channelId) ||
          talkIn(_state, channelId) == null) {
        continue;
      }
      final history = _state.histories[channelId];
      final before = history?.messages.firstOrNull?.messageId;
      if (history == null) {
        yield ReadMessages(channelId: channelId);
      } else if (_state.owed.pages.contains(channelId)) {
        if (_mayReread()) yield ReadMessages(channelId: channelId);
      } else if (reads.isEmpty &&
          _state.faded.containsKey(channelId) &&
          history.hasOlder &&
          before != null) {
        yield ReadMessages(channelId: channelId, before: before);
      }
    }
  }

  /// Beside the messages each one stands among.
  Iterable<Command> _endedWanted(List<Command> commands) sync* {
    if ((_state.serviceVersion ?? 0) < _endedRequestsSince) return;
    for (final channelId in _shownChannels.keys) {
      if (channelById(_state, channelId) == null ||
          commands.any(
            (c) => c is ReadEndedRequests && c.channelId == channelId,
          )) {
        continue;
      }
      final before = endedBefore(_state, channelId);
      if (_state.endedPages[channelId]?.isStale != false) {
        yield ReadEndedRequests(channelId: channelId);
      } else if (before != null) {
        yield ReadEndedRequests(channelId: channelId, before: before);
      }
    }
  }

  /// The files of the messages on screen, those of the newest first. A service sends them whatever version it says, so
  /// only the message tells that it has some.
  Iterable<Command> _filesWanted(List<Command> commands) {
    final reading = {
      for (final c in commands)
        if (c is ReadMessageFiles) c.messageId,
    };
    return _shownChannels.keys
        .expand(
          (id) => _state.histories[id]?.messages.reversed ?? const <Message>[],
        )
        .where(
          (m) =>
              (m.fileCount ?? 0) > 0 &&
              !_state.files.known.contains(m.messageId) &&
              !reading.contains(m.messageId),
        )
        .take(math.max(0, fileReads - reading.length))
        .map(
          (m) =>
              ReadMessageFiles(channelId: m.channelId, messageId: m.messageId),
        );
  }

  Iterable<Command> _requestsWanted(List<Command> commands) {
    final reading = {
      for (final c in commands)
        if (c is ReadRequest) c.requestId,
    };
    return _state.requests
        .map((r) => r.requestId)
        .where(
          (id) =>
              _shownRequests.containsKey(id) &&
              !_state.details.containsKey(id) &&
              !_state.requestRefusals.containsKey(id) &&
              !reading.contains(id),
        )
        .take(math.max(0, requestReads - reading.length))
        .map((id) => ReadRequest(requestId: id));
  }

  /// The reads of version 5: folders, how a bot works, and notices.
  Iterable<Command> _botsWanted(List<Command> commands) sync* {
    final noticesBefore = _state.noticesBefore;
    if (noticesBefore != null &&
        !commands.any((c) => c is ReadRemovedBotNotices)) {
      yield ReadRemovedBotNotices(before: noticesBefore);
    }
    for (final botId in _shownNotices.keys) {
      final notice = noticeOf(_state, botId);
      if (notice == null ||
          _state.folderNotices[botId]?.asked == noticeKey(notice) ||
          commands.any((c) => c is ReadFolderNotices && c.botId == botId)) {
        continue;
      }
      yield ReadFolderNotices(botId: botId);
    }
    if (!canMakeBots(_state)) return;
    for (final botId in _settingsWanted()) {
      if (commands.any((c) => c is ReadBotSettings && c.botId == botId)) {
        continue;
      }
      yield ReadBotSettings(botId: botId);
    }
    for (final path in _shownFolders.keys) {
      final list = _state.folders[path];
      if (list != null && (!list.more || list.failed != null)) continue;
      if (commands.any(
        (c) => c is ReadFolders && (c.path ?? homeFolder) == path,
      )) {
        continue;
      }
      yield ReadFolders(
        path: path == homeFolder ? null : path,
        after: list?.folders.lastOrNull?.name,
      );
    }
  }

  /// Every task that did not end, the pages of ended ones that the screen shows, and each task that is
  /// open by itself.
  Iterable<Command> _tasksWanted(List<Command> commands) sync* {
    if (!hasTasks(_state)) return;
    final HeldTasks(:byId, :open, :requests, :refusals) = _state.tasks;
    bool isReading({required bool ended, BotId? botId}) => commands.any(
      (c) => c is ReadTasks && c.ended == ended && c.botId == botId,
    );
    if ((_shownTasks.isNotEmpty || _shownChannels.isNotEmpty) &&
        open.hasOlder &&
        open.refusal == null &&
        !isReading(ended: false)) {
      yield ReadTasks(ended: false, before: open.first);
    }
    final ended = <BotId?, TaskId?>{
      for (final channelId in _shownChannels.keys)
        if (endedTasksWanted(_state, channelId) case (:final before))
          taskReaderOf(_state, channelId): before,
      for (final botId in _shownEnded.keys)
        if (_state.tasks.ended[botId] case final pages
            when pages == null || !pages.isRead && pages.refusal == null)
          botId: null,
    };
    for (final MapEntry(key: botId, value: before) in ended.entries) {
      if (isReading(ended: true, botId: botId)) continue;
      yield ReadTasks(botId: botId, ended: true, before: before);
    }
    for (final taskId in _shownTask.keys) {
      if (byId.containsKey(taskId) && requests.containsKey(taskId) ||
          refusals.containsKey(taskId) ||
          commands.any((c) => c is ReadTask && c.taskId == taskId)) {
        continue;
      }
      yield ReadTask(taskId: taskId);
    }
  }

  /// Every routine, because what another device wrote of one is told wherever the owner is, and the
  /// last runs of each whose page is open.
  Iterable<Command> _routinesWanted(List<Command> commands) sync* {
    if (!hasRoutines(_state)) return;
    final HeldRoutines(:pages, :runs) = _state.routines;
    if (pages.hasOlder &&
        pages.refusal == null &&
        !commands.any((c) => c is ReadRoutines)) {
      yield ReadRoutines(before: pages.first);
    }
    for (final routineId in _shownRuns.keys) {
      final held = runs[routineId];
      if (_state.routines[routineId] != null &&
          (held == null || !held.isRead && held.refusal == null) &&
          !commands.any(
            (c) => c is ReadRoutineRuns && c.routineId == routineId,
          )) {
        yield ReadRoutineRuns(routineId: routineId);
      }
    }
  }

  /// The look that the page of updates wants as it opens.
  List<Command> _updatesWanted() {
    if (_shownUpdate.isEmpty) return const [];
    final update = _state.update;
    final ended = endToTell(_state);
    // The page says that the last update was left, how it ended, or that this version is new. A look
    // would take that away unread.
    if (updatePage(update) is LeftPage) {
      _looks = false;
    } else if (ended != null) {
      _looks = false;
      _setUpdate(withSeen(update, ended).copyWith(tells: (ended,)));
    } else if (update.now != null && update.hasArrived) {
      _looks = false;
    }
    if (!_looks || !canUpdate(_state)) return const [];
    _looks = false;
    return updatePresses(_state).contains(UpdatePress.look) &&
            !lookedJustNow(update, _now())
        ? const [CommandLookForUpdate()]
        : const [];
  }

  /// The bots of which a screen shows how they work, and it is not known.
  Set<BotId> _settingsWanted() {
    bool isUnread(BotId? botId) {
      final read = _state.settings[botId];
      return read == null || (read.isStale && read.reason == null);
    }

    // The conversation of a bot whose folder is gone says which one it was.
    bool isLost(Bot bot) =>
        isWithoutFolder(bot) &&
        hasEditPage(_state, bot) &&
        _shownChannels.containsKey(channelOfBot(_state, bot.botId)?.channelId);
    return {
      ?_state.draft?.follows,
      for (final botId in [
        ?_state.edit?.botId,
        for (final MapEntry(key: botId, value: saving)
            in _state.savings.entries)
          if (saving.status is Unsure) botId,
        for (final bot in _state.bots)
          if (isLost(bot) || _shownSettings.containsKey(bot.botId)) bot.botId,
      ])
        if (isUnread(botId)) botId,
    };
  }

  /// Takes one of the reads allowed after a loss. Out of them, the pump runs again when one is back.
  bool _mayReread() {
    if (_rereads == 0) return false;
    _rereads--;
    void refill() {
      _refill = ++_rereads < rereads ? _setTimer(refill, rereadRefillMs) : null;
      _pump();
    }

    _refill ??= _setTimer(refill, rereadRefillMs);
    return true;
  }

  void _forget(CommandId commandId) {
    _texts.remove(commandId);
    _askedAs.remove(commandId);
    _unclaimed.remove(commandId);
    _busyTries.remove(commandId);
  }

  /// The service recorded nothing: the same envelope goes again after a wait, a few times.
  void _busy(CommandId commandId, Command command) {
    final tries = (_busyTries[commandId] ?? 0) + 1;
    if (tries < busyTries) {
      _busyTries[commandId] = tries;
      _waiting[commandId] = _timer(() {
        _waiting.remove(commandId);
        _pump();
      }, _jitter(busyFirstMs << (tries - 1)));
      return;
    }
    _busyTries.remove(commandId);
    if (command is Hello || command is CommandReadState) {
      _lost();
      return;
    }
    if (command is MarkRead) _marked.remove(command.channelId);
    // The owner may send it again: its text stays.
    _set(refused(_state, commandId, const Failed(_isBusy)));
    _pump();
  }

  /// The answer to a link that was asked for. Returns whether nothing else is to be done with it.
  bool _linkAnswered(CommandId commandId, Reply reply) {
    void drop(Reason reason) {
      _set(refused(_state, commandId, Failed(reason)));
      _forget(commandId);
    }

    switch (afterLinkAsked(reply, waiting: isMakingLink(_state, commandId))) {
      case LinkAnswer.endLink:
        drop(Unheard.unknownReply);
        if (reply is DeviceLinkMade) {
          _make([EndDeviceLink(linkId: reply.linkId)]);
        }
        return true;
      case LinkAnswer.makeAnother:
        drop(Unheard.unknownReply);
        _make([const CommandMakeDeviceLink()]);
        return true;
      case LinkAnswer.nothing:
        drop(_isBusy);
        _pump();
        return true;
      case LinkAnswer.show || LinkAnswer.sendAgain || LinkAnswer.sayWhy:
        return false;
    }
  }
}

const _isBusy = Rejected(CommandRejectionKnown.busy);

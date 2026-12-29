part of 'client.dart';

/// What comes after the service was asked about this device.
sealed class _Next {
  const _Next();
}

enum _Goes implements _Next {
  /// The socket.
  open,

  /// The same questions, after a wait.
  again,

  /// The owner's name for this device.
  name,
}

/// Nothing more.
final class _Barred extends _Next {
  const _Barred(this.why);
  final Barred why;
}

extension _Connecting on FoldClient {
  void _connect() {
    _generation++;
    _set(_state.copyWith(status: ConnectionStatus.connecting));
    final entry = _entry;
    if (entry != null && _asks) {
      unawaited(_enter(entry));
    } else {
      _open();
    }
  }

  /// Says whether the connection that is being made now is still the one.
  bool Function() _currentOnly() {
    final generation = _generation;
    return () => _running && generation == _generation;
  }

  /// Asks the service about this device, and opens the socket unless it says that the device is not
  /// authorised.
  Future<void> _enter(EntryOptions entry) async {
    final isCurrent = _currentOnly();
    Future<_Next?> knock() async =>
        isCurrent() ? await _knock(entry, isCurrent) : null;
    final inTurn = _link == null ? null : entry.inTurn;
    _Next? next;
    if (inTurn == null) {
      next = await knock();
    } else {
      try {
        next = await inTurn(knock);
      } on Object {
        next = await knock(); // refused a turn, it goes on without one
      }
    }
    if (next == null || !isCurrent()) return;
    switch (next) {
      case _Goes.open:
        _open();
      case _Goes.again:
        _lost();
      case _Goes.name:
        _disconnect();
        _set(_state.copyWith(entry: (EntryNaming(entry.name),)));
      case _Barred(:final why):
        _shutOut(why);
    }
  }

  /// Null once the connection is not the current one.
  Future<_Next?> _knock(EntryOptions entry, bool Function() isCurrent) async {
    final credential = entry.credential;
    Future<Verdict> ask() async => judgeSession(
      await _ask(
        entry.door,
        DoorPath.session,
        sessionBody(credential.key),
        token: credential.token,
      ),
    );
    var session = await ask();
    if (!isCurrent()) return null;
    // Another instance of the app may have paired again since this one read the token.
    if (session is VerdictRefused && await credential.readAgain()) {
      if (!isCurrent()) return null;
      session = await ask();
    }
    if (!isCurrent()) return null;
    // The credential would be good for this run alone, and the link spent.
    if (session is VerdictRefused && !credential.isKept) {
      return const _Barred(BarredHere.notKept);
    }
    final held = _link;
    if (held == null) {
      // What is not known here, the socket finds out.
      return session is VerdictRefused
          ? _Barred(BarredByService(session.why))
          : _Goes.open;
    }
    switch (session) {
      case VerdictOpen.unknown:
        // Used now, the link could be spent on a device that is in already.
        return _notNow();
      case VerdictOpen.older:
        _link = null;
        return _Goes.open;
      case VerdictIn():
        _link = null;
        final name = held.name;
        if (held.isSent && name != null) {
          _say(EntryPaired(name));
        } else {
          _set(_state.copyWith(entry: (const EntryAlreadyIn(),)));
        }
        return _Goes.open;
      case VerdictRefused(:final why):
        _dropAsked();
        // Let in, and not in: another tab's older credential came last, and this one asks again, by
        // the same link. Or the device keeps none, or was removed at once.
        final isUnpaired = why == EntryRefusalKnown.notPaired;
        if (held.timesIn > 0 && (!isUnpaired || held.timesIn == _pairTries)) {
          _link = null;
          return _Barred(
            isUnpaired ? BarredHere.notKept : BarredByService(why),
          );
        }
        return _pair(entry, held, isCurrent);
    }
  }

  /// This device is not in, so what an earlier run of the app asked for is of another time, or of
  /// another service at the same address: the end of a tunnel can lead to one computer after the
  /// other. None of it goes to the service that the link lets this device into. What the owner filled
  /// in stays, because it goes only when they press.
  void _dropAsked() {
    if (_state.pending.isNotEmpty) {
      _state.pending.keys.forEach(_forget);
      _set(
        _state.copyWith(
          pending: const {},
          making: (null,),
          channelActs: const {},
        ),
      );
    }
    // Another copy of the app may have asked since this one started.
    _newBot?.dropAsked();
    _newChannel?.dropAsked();
  }

  /// Uses the link, once the owner named this device.
  Future<_Next?> _pair(
    EntryOptions entry,
    _HeldLink held,
    bool Function() isCurrent,
  ) async {
    final credential = entry.credential;
    final name = held.name;
    final body = pairBody(held.link, credential.key, name ?? entry.name);
    if (body == null) {
      _link = null;
      return const _Barred(BarredHere.linkCut);
    }
    // The owner takes the time they need, so another tab has its turn, and all of this is asked
    // again after it.
    if (name == null) return _Goes.name;
    _link = held.now(isSent: true);
    if (_state.entry == null) {
      _set(_state.copyWith(entry: (EntryPairing(name),)));
    }
    final paired = judgePair(await _ask(entry.door, DoorPath.pair, body));
    // Kept before anything else, also when nobody waits for it any more: the link is spent.
    final isKept = switch (paired) {
      VerdictIn(:final token?) => await credential.keep(token),
      _ => true,
    };
    if (!isCurrent()) return null;
    switch (paired) {
      case VerdictRefused(:final why):
        final barred = BarredByService(why);
        if (!canPass(barred)) _link = null;
        return _Barred(barred);
      case VerdictIn():
        if (!isKept) {
          _link = null;
          return const _Barred(BarredHere.notKept);
        }
        // Whether the device holds a credential that is good, only the service can say.
        _link = held.now(isSent: true, timesIn: held.timesIn + 1);
        return _knock(entry, isCurrent);
      case VerdictOpen():
        return _notNow();
    }
  }

  /// The service said nothing of this device: the app no longer says that it is being authorised,
  /// until it asks again.
  _Next _notNow() {
    if (_state.entry != null) _set(_state.copyWith(entry: (null,)));
    return _Goes.again;
  }

  /// What the door answers. Null when nothing came in time.
  Future<DoorAnswer?> _ask(
    Door door,
    DoorPath path,
    String body, {
    DeviceToken? token,
  }) async {
    final asking = _connecting = Abort();
    final cancel = _timer(asking.give, connectTimeoutMs);
    try {
      return await door.post(path, body, token: token, abort: asking);
    } on Object {
      return null;
    } finally {
      cancel();
    }
  }

  /// Null when nothing came in time.
  Future<FileAnswer?> _askFile(FileId id, Abort abort) async {
    final entry = _entry;
    if (entry == null) return null;
    final asking = Abort();
    abort.onGiven(asking.give);
    final cancel = _setTimer(asking.give, fileTimeoutMs);
    try {
      final EntryOptions(:door, :credential) = entry;
      final request = FileRequest(key: credential.key, fileId: id);
      return await door.file(
        jsonEncode(request.toJson()),
        token: credential.token,
        abort: asking,
      );
    } on Object {
      return null;
    } finally {
      cancel();
    }
  }

  /// Says for a moment that this device got in, while the space comes.
  void _say(Entry entry) {
    _set(_state.copyWith(entry: (entry,)));
    _saying = _setTimer(() {
      _saying = null;
      _set(_state.copyWith(entry: (null,)));
    }, entrySaidMs);
  }

  /// This device is not authorised, or no longer: drops all this client holds of the space, and stops.
  void _shutOut(Barred why, {bool? others}) {
    final lostText = _holdsUnsent;
    stop();
    if (!canPass(why)) _link = null;
    for (final held in <Map<Object?, Object?>>[
      _texts,
      _askedAs,
      _busyTries,
      _shownChannels,
      _shownRequests,
      _shownFolders,
      _shownNotices,
      _shownSettings,
      _shownUpdate,
      _marked,
      _toMark,
    ]) {
      held.clear();
    }
    _unclaimed.clear();
    _newBot?.drop();
    _newChannel?.drop();
    if (_state.removed.isNotEmpty) _removed?.write(null);
    // `_set` would take a request that is gone for one that was answered.
    _state = shutOut(why, lostText: lostText, others: others);
    _publish();
  }

  void _open() {
    final isCurrent = _currentOnly();
    _connectionTimer = _timer(_late, connectTimeoutMs);
    final abort = _connecting = Abort();
    unawaited(_opened(abort, isCurrent));
  }

  Future<void> _opened(Abort abort, bool Function() isCurrent) async {
    final Connection connection;
    try {
      connection = await _transport.connect(
        TransportHandlers(
          frame: (text) {
            if (isCurrent()) _frame(text);
          },
          closed: (reason) {
            if (isCurrent()) _lost(said: reason);
          },
        ),
        abort,
      );
    } on Object {
      if (isCurrent()) _lost();
      return;
    }
    if (!isCurrent()) {
      connection.close();
      return;
    }
    _connectionTimer?.call();
    _connectionTimer = null;
    _connecting = null;
    _connection = connection;
    _asks = false;
    _heard();
    _make([const Hello(contractVersion: contractVersion)]);
  }

  /// [run] unless the connection it was set on is gone by then.
  Cancel _timer(void Function() run, int ms) {
    final isCurrent = _currentOnly();
    return _setTimer(() {
      if (isCurrent()) run();
    }, ms);
  }

  /// Gives the connection up when a command is not answered in time.
  Cancel _unanswered() =>
      _timer(_silent, math.min(2 * _patience, pingAfterMs + giveUpAfterMaxMs));

  /// Something arrived: the quiet starts over. After [pingAfterMs] of it the service is asked whether
  /// it is there, and after [_patience] more the connection is lost. One ping waits at a time,
  /// whatever else arrived since it was sent. A service older than the ping is not asked, and its
  /// silence says nothing: only a command it does not answer does.
  void _heard() {
    _quiet?.call();
    _quiet = null;
    final pinged = _pinged;
    if (pinged != null) {
      pinged();
      _pinged = null;
      _prompt = true;
      _patience = giveUpAfterMs;
    }
    if (_welcomed && (_state.serviceVersion ?? 0) < _pingSince) return;
    _quiet = _timer(() {
      _quiet = _timer(_silent, _patience);
      if (!_welcomed) return;
      _pinged = _timer(() => _pinged = null, giveUpAfterMs);
      if (!_reading((c) => c is CommandPing)) _make([const CommandPing()]);
    }, pingAfterMs);
  }

  void _frame(String text) {
    _heard();
    final ServiceFrame frame;
    try {
      frame = ServiceFrame.fromText(text);
    } on ContractDecodeError {
      // What the frame changed is unknown: start over from a state read.
      _lost();
      return;
    }
    final at = instantOf(switch (frame) {
      EventEnvelope(:final at) => at,
      ReplyEnvelope(:final at) => at,
    });
    if (at != null) _ahead = _now() - at;
    switch (frame) {
      case EventEnvelope():
        final before = _state.owed;
        _set(received(_state, frame, _now()), soon: true);
        if (!identical(_state.owed, before) || frame.event is UpdateChanged) {
          _pump();
        }
      case ReplyEnvelope():
        _replied(frame);
    }
  }

  void _replied(ReplyEnvelope frame) {
    final ReplyEnvelope(:commandId, :reply) = frame;
    final command = _state.pending[commandId];
    final waiting = _inFlight.keys.toList();
    _inFlight.remove(commandId)?.call();
    // The answers come in the order of the commands: those behind this one were held up by it.
    for (final later in waiting.skip(waiting.indexOf(commandId) + 1)) {
      _inFlight[later]?.call();
      _inFlight[later] = _unanswered();
    }
    if (command == null) return;
    if (command is CommandMakeDeviceLink && _linkAnswered(commandId, reply)) {
      return;
    }
    if (reply case CommandRejected(reason: CommandRejectionKnown.busy)
        when command is! CommandPing) {
      _busy(commandId, command);
      return;
    }
    var asked = _state;
    if (command is CommandReadState && reply is StateRead) {
      // Here and not at the `Welcome`: until now the owner saw the space of before, and asked there. Only
      // the hello, this read and a ping go before it.
      asked = _withoutOthers(_state.clientId);
      _seenAs = _state.clientId;
    }
    final next = received(asked, frame, _now());
    // What is not to go on this connection leaves as the state turns live: a listener that hears of it
    // may ask for more, and all that waits goes with that.
    _set(reply is StateRead ? _withoutLate(_withoutUnreadable(next)) : next);
    _forget(commandId);
    if (command is Hello) {
      if (_state.status == ConnectionStatus.outdated) {
        _disconnect();
      } else if (reply is! Welcome) {
        _lost();
      } else {
        _welcomed = true;
        _heard(); // now it is known whether the service answers a ping
        _make([const CommandReadState()]);
      }
      return;
    }
    if (command is CommandReadState) {
      if (reply is! StateRead) {
        _lost();
        return;
      }
      _connectionTimer ??= _timer(() => _stable = true, stableMs);
      for (final asked in _unclaimed) {
        unawaited(_claim(asked, _state.pending[asked]!));
      }
    }
    _pump();
  }

  /// The state without what was asked of another service, which the address of this one led to before.
  /// A device keeps its `clientId` at a service, also when it is paired again, and each draws its own.
  /// It ends as what was never sent does: the draft stays, and so does the text of a message.
  ClientState _withoutOthers(ClientId? now) {
    final seen = _seenAs;
    if (seen != null && seen != now) {
      _marked.clear();
      _toMark.clear();
    }
    var state = _state;
    for (final MapEntry(key: commandId, value: command)
        in _state.pending.entries.toList()) {
      final asked = _askedAs[commandId] ?? seen;
      final isOfNow = command is CommandReadState || command is CommandPing;
      if (isOfNow || asked == null || asked == now) continue;
      if (_unclaimed.contains(commandId)) continue; // see `_claim`
      state = refused(state, commandId, const Failed(Unheard.noAnswer));
      _forget(commandId);
    }
    return state;
  }

  /// A command that an app of before kept with no word of its service goes once the device has the one
  /// that answers now beside it. One that is not to go ends after the state was read, which may have what
  /// another copy of the app made with it.
  Future<void> _claim(CommandId commandId, Command command) async {
    final isCurrent = _currentOnly();
    final kept = command is MakeBot ? _newBot : _newChannel;
    bool isOver() => !isCurrent() || !_unclaimed.contains(commandId);
    // What still waits to be written is not on the device, and another copy may be first.
    await kept?.written;
    final (text, now) = (_texts[commandId], _state.clientId);
    if (isOver() || kept == null || text == null || now == null) return;
    var claim = kept.claim(text, now);
    if (claim == _Claim.wrote) {
      await kept.written;
      if (isOver()) return;
      claim = kept.claim(text, now, again: true);
    }
    switch (claim) {
      case _Claim.held:
        _askedAs[commandId] = now;
        _unclaimed.remove(commandId);
        _pump();
      case _Claim.lost:
        _set(refused(_state, commandId, const Failed(Unheard.noAnswer)));
        _forget(commandId);
      case _Claim.wrote || _Claim.unread:
        _timer(() => unawaited(_claim(commandId, command)), claimAgainMs);
    }
  }

  /// The service would close the connection over a command it cannot read. One of version 5 that
  /// offers less is asked again: it can have made the bot or the channel before, and then gives the
  /// answer it kept.
  ClientState _withoutUnreadable(ClientState read) {
    if ((read.serviceVersion ?? 0) >= abilitiesSince) return read;
    var state = read;
    for (final MapEntry(key: asked, value: command)
        in read.pending.entries.toList()) {
      if (command is! MakeBot &&
          command is! MakeChannel &&
          command is! EditChannel) {
        continue;
      }
      state = refused(
        state,
        asked,
        const Failed(Rejected(CommandRejectionKnown.notOffered)),
      );
      _forget(asked);
    }
    return state;
  }

  /// What was asked of an update on an older connection, and is not to go on this one.
  ClientState _withoutLate(ClientState read) {
    var state = read;
    // It would close the connection over a command it cannot read.
    final isOld = (read.serviceVersion ?? 0) < updatesSince;
    final isLate = serviceNow() - _startedAt > startLastsMs;
    for (final MapEntry(key: commandId, value: command)
        in read.pending.entries.toList()) {
      final goes = switch (command) {
        StartUpdate() => !isOld && !isLate,
        LeaveUpdate() || DismissUpdateNotice() => !isOld,
        _ => true,
      };
      if (goes) continue;
      state = refused(state, commandId, const Failed(Unheard.noAnswer));
      _forget(commandId);
    }
    return state;
  }

  /// Between half and all of [ms], so clients that lost the service together do not return together.
  int _jitter(int ms) => (ms / 2 + _random() * ms / 2).round();

  /// Nothing arrived for too long, as far as an app can tell.
  void _silent() => _lost(isUnheard: true);

  /// No connection came in time. A timer is given this and not [_lost], which has optional parameters:
  /// dart2wasm makes no code for a call of such a function by a shorter type, so in the app's web page
  /// the timer would throw.
  void _late() => _lost();

  void _lost({String said = '', bool isUnheard = false}) {
    final reason = _closeReason(said);
    if (reason == CloseReasonKnown.deviceRemoved) {
      // Said on a connection that was live, so the list of devices is of now. One from before would
      // say nothing.
      final devices = _welcomed ? _state.devices : null;
      _shutOut(
        const BarredByService(EntryRefusalKnown.deviceRemoved),
        others: devices?.any((d) => d.clientId != _state.clientId),
      );
      return;
    }
    if (_connection == null) _asks = true;
    final isSilent = isUnheard || reason == CloseReasonKnown.silent;
    // A connection cut for silence was not good because it lasted: the same slow frame would cut the
    // next one too, as soon and for ever. It was if a ping was answered on it in time.
    if (_stable && (!isSilent || _prompt)) _attempt = 0;
    if (isSilent) _patience = math.min(2 * _patience, giveUpAfterMaxMs);
    // One of the frames not answered is the one the service could not read. Which one is not known.
    final unread = reason == CloseReasonKnown.undecodableFrame
        ? _inFlight.keys.toList()
        : const <CommandId>[];
    _disconnect(reason);
    var state = _state;
    for (final commandId in unread) {
      state = refused(state, commandId, const Failed(Unheard.undecodable));
      _forget(commandId);
    }
    _set(state);
    final delay = math.min(
      reconnectMaxMs,
      reconnectFirstMs << math.min(_attempt, 10),
    );
    _attempt++;
    _connectionTimer = _timer(() {
      _connectionTimer = null;
      _connect();
    }, _jitter(delay));
  }

  void _disconnect([CloseReason? reason]) {
    _generation++;
    _connecting?.give();
    _connecting = null;
    _connection?.close();
    _connection = null;
    _welcomed = false;
    _connectionTimer?.call();
    _connectionTimer = null;
    _quiet?.call();
    _quiet = null;
    _pinged?.call();
    _pinged = null;
    _stable = false;
    _prompt = false;
    for (final timers in [_inFlight, _waiting]) {
      for (final cancel in timers.values) {
        cancel();
      }
      timers.clear();
    }
    final before = _state.pending;
    if (_shownUpdate.isNotEmpty && _reading((c) => c is CommandLookForUpdate)) {
      _looks = true;
    }
    _set(disconnected(_state, closed: reason, clock: _now()));
    for (final commandId in before.keys) {
      if (!_state.pending.containsKey(commandId)) _forget(commandId);
    }
  }
}

/// What a close says. A connection that just broke says nothing, and neither does text that is no reason.
CloseReason? _closeReason(String said) {
  if (said.isEmpty) return null;
  try {
    return CloseReason.fromJson(said);
  } on ContractDecodeError {
    return null;
  }
}

/// How a test drives a client with no service behind it: see `testing.dart`.
extension DrivenClient on FoldClient {
  /// The client goes on from [state] over [connection], as if it had connected and read it.
  void adopt(ClientState state, Connection connection) {
    _connection = connection;
    _running = true;
    _welcomed = true;
    _seenAs = state.clientId;
    _set(state);
    _pump();
  }

  /// A frame arrives.
  void hear(ServiceFrame frame) => _frame(
    jsonEncode(switch (frame) {
      final EventEnvelope event => event.toJson(),
      final ReplyEnvelope reply => reply.toJson(),
    }),
  );

  /// [listener] hears of every command as it is made, those that wait too.
  void onMade(void Function(CommandEnvelope envelope) listener) =>
      _made = listener;
}

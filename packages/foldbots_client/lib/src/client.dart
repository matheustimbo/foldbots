// The client core: connects through a transport, keeps the state, and sends the owner's commands.
// It decides nothing about the business: it shows what the service says and forwards commands.
//
// `state.pending` is the queue: a command enters it when it is made and leaves it with its final
// answer. `_pump` (client_queue.dart) sends what may be sent now and asks for what the screen needs
// and the state does not hold, after every change. client_connection.dart gets the device in and
// keeps the connection.
import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;
import 'dart:typed_data';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'bots.dart';
import 'channels.dart';
import 'collections.dart';
import 'devices.dart';
import 'edit_bot.dart';
import 'entry.dart';
import 'files.dart';
import 'notices.dart';
import 'read.dart';
import 'reduce.dart';
import 'routines.dart';
import 'slices.dart';
import 'state.dart';
import 'status.dart';
import 'store.dart';
import 'tasks.dart';
import 'text.dart';
import 'transport.dart';
import 'update.dart';

part 'client_connection.dart';
part 'client_kept.dart';
part 'client_queue.dart';

typedef Cancel = void Function();

/// Runs `run` after `ms`, once, and returns what cancels it.
typedef SetTimer = Cancel Function(void Function() run, int ms);

/// A text that the device keeps between two runs of the app.
final class KeptText {
  const KeptText({
    required this.read,
    required this.write,
    this.written,
    this.watch,
  });

  /// What is kept now, which another window may have written since: not a copy of the start. It throws
  /// when the device cannot say now, which is not the same as nothing. What waits to be [written] counts.
  final String? Function() read;

  /// Null: nothing is kept any more.
  final void Function(String? text) write;

  /// Ends when no write waits any more. From then on [read] gives what the device has, which is not what
  /// was written when it did not take it. Null: a write never waits.
  final Future<void> Function()? written;

  /// Tells when another window of the app wrote.
  final void Function(void Function() changed)? watch;
}

/// The most notices that one command dismisses (the contract's bound).
const _noticesMax = 50;

/// The wait before reconnecting doubles from the first to the longest.
const reconnectFirstMs = 500;
const reconnectMaxMs = 30000;

/// A connection that lasted this long was good: the next loss starts from the first wait again.
const stableMs = 10000;

/// A transport that has not connected by then: the connection is lost.
const connectTimeoutMs = 15000;

/// So is it when a command is not answered by then. As long as two waits for a sign of life, and it
/// grows with them.
const replyTimeoutMs = 2 * giveUpAfterMs;

/// The first contract version whose service keeps the requests that ended, and gives them back.
const _endedRequestsSince = 3;

/// The first contract version whose service answers a ping. An older one spends memory on each.
const _pingSince = 3;

/// How often a busy service is asked again on its own, and the first wait, which doubles.
const busyTries = 5;
const busyFirstMs = 1000;

/// Reads after lost events: this many at once, then one per refill, however many events are lost.
const rereads = 3;
const rereadRefillMs = 10000;

/// After this long the device is asked again what it keeps, when it could not say.
const claimAgainMs = 1000;

/// Whole requests read at a time.
const requestReads = 4;

/// After an answer, and again when the answered request leaves the screen, no other request takes an
/// answer for this long, a refusal included: the next one's button may have moved under the finger.
/// It is longer than the slowest double click a system can be set to (900 ms on Windows; 500 ms is
/// usual), and shorter than it takes to read what the next request asks.
const answerGuardMs = 1000;

/// How often a link is used for a credential that this device then holds.
const _pairTries = 4;

/// The longest name of a device, in Unicode code points (the contract's bound).
const deviceNameMax = 40;

/// A name the service takes for a device.
bool isDeviceName(String called) {
  final name = wellFormed(called).trim();
  return !isBlank(name) && codePoints(name) <= deviceNameMax;
}

/// How long the app says that this device got in.
const entrySaidMs = 3000;

/// Events that arrive together reach the screen together, at most this often.
const publishEveryMs = 50;

/// The owner's answer to a request, before the client adds the approval token.
sealed class Choice {
  const Choice();
}

enum PlainChoice implements Choice {
  approveOnce,
  approveForSession,
  deny,
  cancelTask,
  dismiss,
}

/// The answers to a bot's questions.
final class OwnReplies extends Choice {
  const OwnReplies(this.replies);
  final List<QuestionReply> replies;
}

/// A refusal in the owner's own words.
final class OwnNote extends Choice {
  const OwnNote(this.note);
  final String note;
}

/// Whether an app that the service gives may load itself again on another version.
enum LoadAgain {
  /// The version that runs is the one this app came with, or there is no connection to get another by.
  notNeeded,

  /// The owner wrote or chose something that is not sent, and would lose it.
  losesUnsent,

  /// Something the owner asked for has no answer yet.
  awaitsAnswer,

  /// Nothing is lost.
  ready,
}

class FoldClient {
  FoldClient(
    this._transport, {
    EntryOptions? entry,
    this.origin,
    KeptText? removed,
    KeptText? newBot,
    KeptText? newChannel,
    this._updatesSeen,
    bool arrived = false,
    CommandId Function()? newCommandId,
    SetTimer? setTimer,
    int Function()? now,
    double Function()? random,
    this._publishMs = publishEveryMs,
  }) : _newBot = newBot == null ? null : _sharedBot(newBot),
       _newChannel = newChannel == null ? null : _sharedChannel(newChannel),
       _removed = removed,
       _newCommandId = newCommandId ?? _drawnId,
       _setTimer = setTimer ?? _defaultTimer,
       _now = now ?? _monotonic(),
       _random = random ?? math.Random.secure().nextDouble,
       _entry = entry,
       _link = switch (entry?.link) {
         final link? => _HeldLink(link),
         null => null,
       } {
    if (entry case EntryOptions(:final ServiceDoor door, :final credential)) {
      credential.checkIsFor(door.service);
    }
    _state = ClientState(
      removed: readRemoved(removed == null ? null : _thereIn(removed)?.$1),
      update: HeldUpdate(
        seen: readSeen(
          _updatesSeen == null ? null : _thereIn(_updatesSeen)?.$1,
        ),
        hasArrived: arrived,
      ),
    );
    _restoreNewBot(_newBot?.takeUp(_canReadBot));
    _restore<MakeChannel>(
      decodeKeptChannel(_newChannel?.takeUp(_newChannel.holdsAsked)),
    );
    _store = SliceStore(_state);
    slices = Slices(_store);
    _files = FileShelf(_askFile, _setTimer);
    removed?.watch?.call(() {
      // Not by `_set`, which would write it back, over what the other window wrote since.
      final there = _thereIn(removed);
      if (there == null) return;
      _state = _state.copyWith(removed: readRemoved(there.$1));
      _publish();
    });
  }

  final Transport _transport;

  /// By which this client reaches the service, for a link when the service names no address of its own.
  final String? origin;
  final EntryOptions? _entry;
  final KeptText? _removed;
  final _SharedText<MakeBot>? _newBot;
  final _SharedText<MakeChannel>? _newChannel;

  /// The updates whose end the owner saw, so each is told once.
  final KeptText? _updatesSeen;
  final CommandId Function() _newCommandId;
  final SetTimer _setTimer;
  final int Function() _now;
  final double Function() _random;
  final int _publishMs;

  late ClientState _state;
  late final SliceStore _store;
  late final FileShelf _files;
  final _listeners = <void Function()>[];
  void Function(CommandEnvelope envelope)? _made;
  bool _running = false;

  // The connection. `_generation` grows with each one and each loss, so a stale one's callbacks do nothing.
  int _generation = 0;
  Connection? _connection;

  /// The link that opened the app, while it may still be of use.
  _HeldLink? _link;

  /// The service is asked about this device before the next connection: at the start, and after one
  /// that never opened.
  bool _asks = true;

  /// Runs while the app says that this device got in.
  Cancel? _saying;

  /// Runs until the time of the link this client made is over.
  Cancel? _linkTimer;

  /// This client's clock less the service's, by the last frame. Null: none came yet.
  int? _ahead;

  /// Runs until the time of the next lost answer is over, which is `at`.
  ({int at, Cancel cancel})? _lostAnswers;
  final _unsent = <bool Function()>[];

  /// Gives up a connection still being made, or a question to the door.
  Abort? _connecting;
  bool _welcomed = false;
  int _attempt = 0;

  /// How long a silence after a ping may last. An app hears of a frame only when all of it is there,
  /// so a long one on a slow network looks like silence: each connection given up for it doubles the
  /// wait of the next, until a ping is answered within the first wait again.
  int _patience = giveUpAfterMs;

  /// This connection lasted [stableMs].
  bool _stable = false;

  /// A ping was answered within the first wait on this connection.
  bool _prompt = false;

  /// Runs for the first wait after a ping, while nothing arrives.
  Cancel? _pinged;

  /// The timers of this connection: connecting, or how long it lasted.
  Cancel? _connectionTimer;

  /// Runs while nothing arrives on this connection: first until a ping, then until it is given up.
  Cancel? _quiet;

  /// Commands sent on this connection and not answered yet, each with its timeout.
  final _inFlight = <CommandId, Cancel>{};

  /// The exact text of each command that may be sent again.
  final _texts = <CommandId, String>{};

  /// Who this device is to the service whose space the owner sees: that of the last state read. The
  /// service that answers now says who it is there before it gives its state, so `_state.clientId` can
  /// be of another one. Null: no state was read yet.
  ClientId? _seenAs;

  /// Who this device was to the service that each command was asked of, for those of an earlier run
  /// of the app. The others were asked as [_seenAs].
  final _askedAs = <CommandId, ClientId>{};

  /// Those of an earlier run that were kept with no word of the service. None goes before [_claim].
  final _unclaimed = <CommandId>{};
  final _busyTries = <CommandId, int>{};

  /// Commands a busy service gets again after a wait.
  final _waiting = <CommandId, Cancel>{};

  // What the screen shows, counted, because two views can show the same thing.
  final _shownChannels = <ChannelId, int>{};
  final _shownRequests = <BotRequestId, int>{};
  final _shownFolders = <FolderPath, int>{};
  final _shownNotices = <BotId, int>{};
  final _shownSettings = <BotId, int>{};
  final _shownUpdate = <Symbol, int>{};
  final _shownTasks = <Symbol, int>{};
  final _shownEnded = <BotId?, int>{};
  final _shownTask = <TaskId, int>{};
  final _shownRuns = <RoutineId, int>{};

  /// The page of updates opened, and wants a look for a newer version.
  bool _looks = false;

  /// When the owner started the update that has no answer yet, by the service's clock. This device's
  /// own may stand still while it sleeps.
  int _startedAt = 0;

  /// Runs until the change of version takes longer than it should.
  Cancel? _changeTimer;

  int _rereads = rereads;
  Cancel? _refill;

  /// The last message each channel was marked read up to, and the one to mark next.
  final _marked = <ChannelId, MessageId>{};
  final _toMark = <ChannelId, MessageId>{};
  Cancel? _publishing;

  /// While an answer is this fresh, only this request can be answered.
  _Guard? _justAnswered;

  // Reading

  /// All that the client holds, now. A screen listens to [slices] instead.
  ClientState get state => _state;

  /// The parts of the state, each heard on its own.
  late final Slices slices;

  /// [listener] runs after any change. Returns what stops it.
  Cancel listen(void Function() listener) {
    _listeners.add(listener);
    return () => _listeners.remove(listener);
  }

  /// The clock that `endsAt` of a link is on, and `pressedAt` of [answer], in ms.
  int clock() => _now();

  /// The time that it is for the service, in ms. This device's clock may be minutes off, and what the
  /// service dates is counted against its own.
  int serviceNow() => switch (_ahead) {
    null => DateTime.now().millisecondsSinceEpoch,
    final ahead => _now() - ahead,
  };

  void start() {
    if (_running) return;
    _running = true;
    _asks = true;
    _connect();
  }

  void stop() {
    _running = false;
    _files.clear();
    _disconnect();
    _refill?.call();
    _refill = null;
    _publishing?.call();
    _publishing = null;
    _saying?.call();
    _saying = null;
    _justAnswered?.cancel();
    _justAnswered = null;
    _changeTimer?.call();
    _changeTimer = null;
    // The code of a link is not to outlive what shows it.
    _set(
      _state.copyWith(
        link: (null,),
        savings: const {},
        pauses: const {},
        botRemovals: const {},
        tasks: _state.tasks.copyWith(cancels: const {}),
        routines: _state.routines.copyWith(acts: const {}),
      ),
    );
  }

  // How this device gets in

  /// The owner names this device, and it uses its link. Returns whether the name is one.
  bool enter(String called) {
    final name = wellFormed(called).trim();
    final link = _link;
    if (_state.entry is! EntryNaming || link == null || !isDeviceName(name)) {
      return false;
    }
    _link = link.now(name: name);
    _set(_state.copyWith(entry: (EntryPairing(name),)));
    _connect();
    return true;
  }

  /// The owner read that this device was in already.
  void goOn() {
    if (_state.entry is EntryAlreadyIn) _set(_state.copyWith(entry: (null,)));
  }

  /// Asks the service again now: with the same link after a refusal that can pass, or instead of the
  /// wait before the next try.
  void tryAgain() {
    final entry = _state.entry;
    final link = _link;
    if (entry is EntryBarred && link != null) {
      _set(_state.copyWith(entry: (EntryPairing(link.name ?? ''),)));
      start();
    } else if (entry == null &&
        _running &&
        _state.status == ConnectionStatus.offline) {
      _connectionTimer?.call();
      _connectionTimer = null;
      _connect();
    }
  }

  /// [check] says whether the screen holds something the owner wrote and did not send. Returns the release.
  Cancel holdsUnsent(bool Function() check) {
    _unsent.add(check);
    return () => _unsent.remove(check);
  }

  // What the screen shows

  /// Keeps a channel's history read while it is on screen. Returns the release.
  Cancel show(ChannelId channelId) => _hold(_shownChannels, channelId);

  /// Keeps a request's detail read while it is on screen. Returns the release.
  Cancel showRequest(BotRequestId requestId) =>
      _hold(_shownRequests, requestId);

  /// Keeps a folder's list read while it is on screen. Returns the release.
  Cancel showFolder(FolderPath path) => _hold(_shownFolders, path);

  /// Forgets the lists of folders: no event says that one came or went, so each screen that shows
  /// them reads them again.
  void forgetFolders() {
    if (_state.folders.isNotEmpty) _set(_state.copyWith(folders: const {}));
    _pump();
  }

  /// Keeps every notice of a bot read, those that wait too, while they are on screen. Returns the release.
  Cancel showNotices(BotId botId) => _hold(_shownNotices, botId);

  /// Keeps how a bot works read, and where, while it is on screen. Returns the release.
  Cancel showSettings(BotId botId) => _hold(_shownSettings, botId);

  /// The page of updates is on screen. As it opens, the computer looks for a newer version. Returns
  /// the release.
  Cancel showUpdate() {
    _looks = true;
    final release = _hold(_shownUpdate, #page);
    return () {
      release();
      if (_shownUpdate.isNotEmpty) return;
      // What came of a press is of the page that was open. One that has no answer yet goes on.
      if (_state.update.asked?.status is! Sending) forgetUpdateAsked();
      passLeft();
      if (_state.update.tells != null) {
        _setUpdate(_state.update.copyWith(tells: (null,)));
      }
    };
  }

  /// Keeps every task that did not end read, while they are on screen. A conversation that is shown
  /// does so too. Returns the release.
  Cancel showOpenTasks() => _hold(_shownTasks, #open);

  /// Keeps the tasks that ended last read while they are on screen: of one bot, or of all. Returns the
  /// release.
  Cancel showEndedTasks({BotId? of}) => _hold(_shownEnded, of);

  /// Keeps one task read, with the owner's message that began it, while it is on screen. Returns the
  /// release.
  Cancel showTask(TaskId taskId) => _hold(_shownTask, taskId);

  /// Keeps the last runs of a routine read while its page is on screen. The routines themselves are
  /// always read. Returns the release.
  Cancel showRoutineRuns(RoutineId routineId) => _hold(_shownRuns, routineId);

  Cancel _hold<K>(Map<K, int> shown, K key) {
    shown[key] = (shown[key] ?? 0) + 1;
    _pump();
    var isHeld = true;
    return () {
      if (!isHeld) return;
      isHeld = false;
      final left = (shown[key] ?? 1) - 1;
      if (left == 0) {
        shown.remove(key);
      } else {
        shown[key] = left;
      }
    };
  }

  /// Reads the page before the oldest message held, or the newest one when none is. Also after a
  /// refused read.
  void readOlder(ChannelId channelId) {
    if (_reading((c) => c is ReadMessages && c.channelId == channelId)) return;
    final history = _state.histories[channelId];
    final before = history?.messages.firstOrNull?.messageId;
    if (history == null) {
      _make([ReadMessages(channelId: channelId)]);
    } else if (history.hasOlder && before != null) {
      _make([ReadMessages(channelId: channelId, before: before)]);
    }
  }

  /// Reads the tasks that ended before those held, of one bot or of all.
  void readOlderTasks({BotId? of}) {
    final list = _state.tasks.endedList(of);
    if (!hasTasks(_state) ||
        !list.hasOlder ||
        _reading((c) => c is ReadTasks && c.ended && c.botId == of)) {
      return;
    }
    _make([
      ReadTasks(botId: of, ended: true, before: _state.tasks.ended[of]?.first),
    ]);
  }

  /// Reads the tasks again after a refused read.
  void readTasksAgain() {
    final HeldTasks(:open, :ended) = _state.tasks;
    _set(
      _state.copyWith(
        tasks: _state.tasks.copyWith(
          open: open.refused(null),
          ended: ended.map((of, pages) => MapEntry(of, pages.refused(null))),
          refusals: const {},
        ),
      ),
    );
    _pump();
  }

  /// Reads the runs of a routine that were before those held.
  void readOlderRuns(RoutineId routineId) {
    final held = _state.routines.runs[routineId];
    if (held == null ||
        !held.hasOlder ||
        _reading((c) => c is ReadRoutineRuns && c.routineId == routineId)) {
      return;
    }
    _make([
      ReadRoutineRuns(
        routineId: routineId,
        before: held.runs.firstOrNull?.runId,
      ),
    ]);
  }

  /// Reads the routines, and the runs of each, again after a refused read.
  void readRoutinesAgain() {
    final HeldRoutines(:pages, :runs) = _state.routines;
    _set(
      _state.copyWith(
        routines: _state.routines.copyWith(
          pages: pages.refused(null),
          runs: runs.map((id, held) => MapEntry(id, held.refused(null))),
        ),
      ),
    );
    _pump();
  }

  /// The bytes of a file that is `ready`, when they are here already.
  Uint8List? fileHere(FileId id) => _files.here(id);

  /// The bytes of a file that is `ready`. They are asked for a few times, and then it fails with a [FileTrouble]. To
  /// ask again, call it again.
  Future<Uint8List> file(FileId id) => _files.get(id);

  /// Reads a request again after a refused read.
  void readRequest(BotRequestId requestId) {
    if (!_reading((c) => c is ReadRequest && c.requestId == requestId)) {
      _make([ReadRequest(requestId: requestId)]);
    }
  }

  /// The owner saw the channel up to a message. One command at a time, for the newest message seen.
  void markRead(ChannelId channelId, MessageId upTo) {
    final channel = channelById(_state, channelId);
    if (channel == null ||
        channel.unread == 0 ||
        channel.readUpTo == upTo ||
        _marked[channelId] == upTo) {
      return;
    }
    _toMark[channelId] = upTo;
    _pump();
  }

  // The owner's commands

  /// Sends a picture for a message that is about to go, and gives what names it there. The caller already took out of
  /// it what a photo says of itself, and made it no larger than [uploadBytesMax]. Fails with a [FileTrouble].
  Future<AttachmentRef> upload(Uint8List bytes) async {
    final entry = _entry;
    if (entry == null || bytes.isEmpty || bytes.length > uploadBytesMax) {
      throw FileTrouble.notNow;
    }
    final asking = Abort();
    final cancel = _setTimer(asking.give, fileTimeoutMs);
    try {
      final EntryOptions(:door, :credential) = entry;
      final answer = await door.post(
        DoorPath.upload,
        jsonEncode({'key': credential.key.value, 'bytes': base64Encode(bytes)}),
        token: credential.token,
        abort: asking,
      );
      if (answer.status != 200) throw FileTrouble.notNow;
      final ref = AttachmentRef.fromJson(jsonDecode(answer.body));
      if (ref.sizeBytes != BigInt.from(bytes.length)) throw FileTrouble.notNow;
      // The file in the message has this id, so its bytes need not come back.
      _files.put(FileId(ref.attachmentId.value), bytes);
      return ref;
    } on Object {
      // No answer, or one that says no: either way the message does not go, and the owner may try again.
      throw FileTrouble.notNow;
    } finally {
      cancel();
    }
  }

  /// Posts a message as the owner. A text past the contract's bound goes as several, in order: none
  /// leaves before the ones ahead of it were accepted, and when one stops the rest stop with it. Only
  /// the bots in [to] answer; null, all of the channel do.
  List<CommandId> postMessage(
    ChannelId channelId,
    String text, {
    List<BotId>? to,
    List<AttachmentRef> attachments = const [],
  }) => _make([
    for (final (index, piece) in splitText(
      wellFormed(text),
      limit: textMax - (attachments.isEmpty ? 0 : attachments.length + 1),
    ).indexed)
      PostMessage(
        channelId: channelId,
        text: piece,
        attachments: index == 0 ? List.unmodifiable(attachments) : const [],
        to: to,
      ),
  ]);

  /// Answers a request with one of the answers it offers. The first answer wins: while it is on its
  /// way or accepted, another does nothing. An approval needs the whole request read by this client
  /// on this connection, of a kind this build knows, and carries that read's token. A refusal needs
  /// none of it, and is kept while disconnected: it lets the bot do nothing, a request never changes,
  /// and the service rejects it when the request ended meanwhile. Right after an answer to another
  /// request, none is taken: see [answerGuardMs]. [pressedAt] is when the owner pressed, by [clock],
  /// which a busy app hears of late. Without it, that is not known, and none is taken until both the
  /// time and its timer are over. Returns whether it was made.
  bool answer(BotRequestId requestId, Choice choice, {int? pressedAt}) {
    final answer = _state.answers[requestId];
    if (!_state.requests.any((r) => r.requestId == requestId) ||
        (answer != null && answer.status is! Failed)) {
      return false;
    }
    final guard = _justAnswered;
    if (guard != null &&
        guard.requestId != requestId &&
        (pressedAt == null
            ? !guard.isOver || _now() < guard.until
            : pressedAt < guard.until)) {
      return false;
    }
    final fresh = _state.details[requestId];
    final read = fresh ?? _state.fadedDetails[requestId];
    if (read == null) return false;
    final offered = offeredAnswers(read.request);
    ApprovalToken? tokenFor(ApprovalKnown approval) =>
        offered.approvals.contains(approval) ? fresh?.approvalToken : null;
    RequestReply? refusal(RefusalKnown refusal, RequestReply reply) =>
        offered.refusals.contains(refusal) ? reply : null;
    final reply = switch (choice) {
      PlainChoice.approveOnce => switch (tokenFor(ApprovalKnown.approveOnce)) {
        final token? => OnceApproval(approvalToken: token),
        null => null,
      },
      PlainChoice.approveForSession => switch (tokenFor(
        ApprovalKnown.approveForSession,
      )) {
        final token? => SessionApproval(approvalToken: token),
        null => null,
      },
      OwnReplies(:final replies) => switch (tokenFor(ApprovalKnown.reply)) {
        final token? => Replies(
          approvalToken: token,
          replies: [
            for (final QuestionReply(:chosen, :ownWords) in replies)
              QuestionReply(
                chosen: chosen,
                ownWords: ownWords == null ? null : wellFormed(ownWords),
              ),
          ],
        ),
        null => null,
      },
      PlainChoice.deny => refusal(RefusalKnown.deny, const RequestReplyDeny()),
      PlainChoice.cancelTask => refusal(
        RefusalKnown.cancelTask,
        const RequestReplyCancelTask(),
      ),
      PlainChoice.dismiss => refusal(
        RefusalKnown.dismiss,
        const RequestReplyDismiss(),
      ),
      OwnNote(:final note) => refusal(
        RefusalKnown.denyWithNote,
        DenialNote(note: wellFormed(note)),
      ),
    };
    if (reply == null) return false;
    if (answer != null) _forget(answer.commandId);
    _make([AnswerBotRequest(requestId: requestId, reply: reply)]);
    _guard(requestId);
    return true;
  }

  void _guard(BotRequestId requestId) {
    _justAnswered?.cancel();
    final guard = _Guard(requestId, _now() + answerGuardMs);
    guard.cancel = _setTimer(() => guard.isOver = true, answerGuardMs);
    _justAnswered = guard;
  }

  /// The owner saw the notice of what happened while they were away.
  void dismissAway() {
    final away = _state.away;
    if (away == null || away.dismissed || _reading((c) => c is DismissAway)) {
      return;
    }
    _make([DismissAway(since: away.since)]);
  }

  /// Sends again what the service did not take of a text, in order. A busy one recorded nothing, so
  /// the same envelopes go, with the same ids. A full space, or a bot with too many messages waiting,
  /// was its answer to those ids, and stays so: the text goes as a new one.
  void retry(CommandId textId) {
    // The conversation of a bot that was removed takes nothing any more.
    if (_state.outgoing.any(
      (o) => o.textId == textId && channelById(_state, o.channelId) == null,
    )) {
      return;
    }
    final stopped = [
      for (final o in _state.outgoing)
        if (o case Outgoing(status: Failed(:final reason))
            when o.textId == textId)
          (part: o, reason: reason),
    ];
    final refusedFull = [
      for (final (:part, :reason) in stopped)
        if (isKeptRefusal(reason)) part,
    ];
    if (refusedFull.isNotEmpty) {
      dismiss(textId);
      _make([
        for (final Outgoing(:channelId, :text, :to, :attachments)
            in refusedFull)
          PostMessage(
            channelId: channelId,
            text: text,
            attachments: attachments,
            to: to,
          ),
      ]);
      return;
    }
    var state = _state;
    for (final (:part, :reason) in stopped) {
      final text = _texts[part.commandId];
      if (isRetryable(reason) && text != null) {
        state = sent(state, CommandEnvelope.fromText(text), textId);
      }
    }
    _set(state);
    _pump();
  }

  /// Drops what was not sent of a text.
  void dismiss(CommandId textId) {
    bool isDropped(Outgoing o) => o.textId == textId && o.status is Failed;
    for (final o in _state.outgoing) {
      if (isDropped(o)) _forget(o.commandId);
    }
    _set(
      _state.copyWith(
        outgoing: [
          for (final o in _state.outgoing)
            if (!isDropped(o)) o,
        ],
      ),
    );
  }

  /// The owner has a text back that was not sent. Returns what was left of it.
  String takeBack(CommandId textId) {
    final text = [
      for (final o in _state.outgoing)
        if (o.textId == textId && o.status is Failed) o.text,
    ].join();
    dismiss(textId);
    return text;
  }

  // Updates

  void _setUpdate(HeldUpdate update) => _set(_state.copyWith(update: update));

  /// Looks for a newer version. Returns whether the minute since the last look is over: before that
  /// nobody is asked, and the page can say so.
  bool lookForUpdate() {
    if (!_isLive || !updatePresses(_state).contains(UpdatePress.look)) {
      return true;
    }
    if (lookedJustNow(_state.update, _now())) return false;
    if (_reading((c) => c is CommandLookForUpdate)) return true;
    // Whoever asks for a look goes on from how the last update ended.
    _setUpdate(_state.update.copyWith(tells: (null,)));
    _make([const CommandLookForUpdate()]);
    return true;
  }

  /// Begins to bring the offer the owner said yes to. Does nothing when it is not the one there is.
  /// The bots stop when the version changes: `botsAtWork` says which are in the middle of something.
  void startUpdate(UpdateOfferId offerId) {
    if (!_isLive ||
        _state.update.now?.offer?.offerId != offerId ||
        !updatePresses(_state).contains(UpdatePress.start) ||
        _reading((c) => c is StartUpdate)) {
      return;
    }
    _startedAt = serviceNow();
    _make([StartUpdate(offerId: offerId)]);
  }

  /// Leaves the update that the owner sees under way. Does nothing when it is not the one there is.
  void leaveUpdate(UpdateRunId runId) {
    if (!_isLive ||
        _state.update.now?.run?.runId != runId ||
        !updatePresses(_state).contains(UpdatePress.leave) ||
        _reading((c) => c is LeaveUpdate)) {
      return;
    }
    _make([LeaveUpdate(runId: runId)]);
  }

  /// The owner read that the last update was left, and goes on.
  void passLeft() {
    final update = _state.update;
    if (updatePage(update) case LeftPage(:final left)) {
      _setUpdate(withSeen(update, left.run.runId));
      _pump();
    }
  }

  /// The owner read what came of their last press.
  void forgetUpdateAsked() {
    if (_state.update.asked == null) return;
    _setUpdate(_state.update.copyWith(asked: (null,)));
  }

  /// The owner was told that this app is of another version now.
  void knowArrival() {
    if (!_state.update.hasArrived) return;
    _setUpdate(_state.update.copyWith(hasArrived: false));
  }

  /// The owner saw the notice that another device began an update.
  void dismissUpdateNotice(UpdateNoticeId noticeId) {
    final shown = shownUpdateNotice(_state.update, _state.clientId);
    if (shown?.noticeId != noticeId ||
        (_state.serviceVersion ?? 0) < updatesSince ||
        _reading((c) => c is DismissUpdateNotice && c.noticeId == noticeId)) {
      return;
    }
    _make([DismissUpdateNotice(noticeId: noticeId)]);
  }

  /// Whether this app may load itself again now, once `slices.hasNewPage` is true. It is for an app
  /// that the service gives, as the web build. What the owner writes on a screen is in no state, so
  /// ask again every second, and load only after two [LoadAgain.ready] in a row: an owner who erased
  /// a text may be about to write another. [holdsUnsent] says what the screens hold.
  LoadAgain mayLoadAgain() {
    if (!hasNewPage(_state)) return LoadAgain.notNeeded;
    if (losesOnClosing) return LoadAgain.losesUnsent;
    // An answer on its way is not a text, and would be lost with no word.
    return _reading((c) => !isRead(c))
        ? LoadAgain.awaitsAnswer
        : LoadAgain.ready;
  }

  /// Whether to close this app now would lose something that the owner wrote or asked for: a text that
  /// was not sent, or a bot or a channel that the device does not keep, as while it keeps what another
  /// copy of the app asked for. No listener hears of what that copy does, so ask as the app closes.
  bool get losesOnClosing => _holdsUnsent || _losesDraft;

  bool get _holdsUnsent =>
      hasUnsentText(_state) || _unsent.any((check) => check());

  /// A bot filled in or asked for, or a channel asked for, which this device does not keep. Or a
  /// channel filled in, or a bot changed, which none keeps.
  bool get _losesDraft {
    final channel = _state.channelDraft;
    return ((_state.draft?.touched == true || _isMakingBot) &&
            _newBot?.holdsOwn != true) ||
        (_state.channelActs[null]?.status is Sending &&
            _newChannel?.holdsOwn != true) ||
        (channel != null && isChannelChanged(channel)) ||
        hasBotEdit(_state);
  }

  // The owner's devices

  /// Removes a device. Without a connection it fails at once: one that waited would happen when the
  /// owner no longer looks. Does nothing while the same one is on its way.
  void removeDevice(ClientId clientId) {
    final removal = _state.removals[clientId];
    if (_state.devices?.any((d) => d.clientId == clientId) != true ||
        (removal != null && removal is! Failed)) {
      return;
    }
    if (_isLive) {
      _make([RemoveDevice(clientId: clientId)]);
    } else {
      _set(removalFailed(_state, clientId, Unheard.noAnswer));
    }
  }

  /// The owner goes on from a removal that failed.
  void forgetRemoval(ClientId clientId) {
    if (_state.removals[clientId] is! Failed) return;
    _set(_state.copyWith(removals: _state.removals.minus(clientId)));
  }

  /// The owner looked at who the removed devices had let in, and keeps them. A device that is still
  /// in has not left, and who it let in is still to look at.
  void keepRest() {
    final devices = _state.devices ?? const <Device>[];
    _set(
      _state.copyWith(
        removed: keptNotes(devices, [
          for (final note in _state.removed)
            devices.any((d) => d.clientId == note.clientId)
                ? note
                : RemovedDevice(
                    clientId: note.clientId,
                    name: note.name,
                    letIn: note.letIn,
                    looked: true,
                  ),
        ], _state.clientId),
      ),
    );
  }

  /// The owner knows the device that came in.
  void noticeDevice(ClientId clientId) {
    final device = _state.devices?.find((d) => d.clientId == clientId);
    if (device == null || device.noticed) return;
    if (!_reading((c) => c is NoticeDevice && c.clientId == clientId)) {
      _make([NoticeDevice(clientId: clientId)]);
    }
  }

  /// The owner knows the bots in folders of theirs. It names each notice they saw, and no other.
  void noticeBots(List<HeldNotice> held) {
    for (var from = 0; from < held.length; from += _noticesMax) {
      _make([
        NoticeBots(
          notices: [
            for (final each in held.skip(from).take(_noticesMax))
              SeenNotice(botId: each.bot.botId, noticeId: each.notice.noticeId),
          ],
        ),
      ]);
    }
  }

  /// Makes a link for another device, unless one is open or on its way. It ends any other link of the space.
  void askForLink() {
    final link = _state.link;
    if (_state.devices == null || link is LinkMaking || link is LinkOpen)
      return;
    if (_isLive) {
      _make([const CommandMakeDeviceLink()]);
    } else {
      _set(_state.copyWith(link: (const LinkFailed(Unheard.noAnswer),)));
    }
  }

  /// The owner leaves the place where a link stands. One that is open stays so, for them to come back to it.
  void leaveLink() {
    switch (_state.link) {
      case null:
        return;
      case LinkOpen(:final linkId, :final cancel):
        if (cancel is Failed) _set(withCancel(_state, linkId, null));
      default:
        _set(_state.copyWith(link: (null,)));
    }
  }

  /// Cancels the open link. It lets a device in until the service says that it is cancelled, so it
  /// stays. Without a connection it fails at once: one that waited would leave the owner thinking
  /// that nobody gets in.
  void endLink() {
    final link = _state.link;
    if (link is! LinkOpen || link.cancel is Sending) return;
    if (_isLive) {
      _make([EndDeviceLink(linkId: link.linkId)]);
    } else {
      _set(withCancel(_state, link.linkId, const Failed(Unheard.noAnswer)));
    }
  }

  // The bot the owner makes

  /// The page that makes a bot opens: on what the owner had filled in, or on a new one.
  void openDraft() {
    if (_state.draft != null || !canMakeBots(_state)) return;
    _set(
      _state.copyWith(
        draft: (newDraft(pageFor(_state), _random, lastMade(_state)),),
        making: _isMakingBot ? null : (null,),
      ),
    );
    _pump();
  }

  /// The owner changes what they filled in. What the last try came to is over with it. While a bot
  /// is being made it stays as it was asked for.
  void changeDraft(
    BotDraft Function(BotDraft draft, double Function() random) change,
  ) {
    final draft = _state.draft;
    if (draft == null || _isMakingBot) return;
    final next = change(draft, _random);
    _set(
      _state.copyWith(
        draft: (
          next.copyWith(
            touched: true,
            follows: next.work != draft.work ? (null,) : null,
          ),
        ),
        making: (null,),
      ),
      byOwner: true,
    );
  }

  /// The owner leaves the page. Only what they changed is kept. Returns whether something was, which is
  /// false while the device keeps what another copy of the app asked for: this one holds it then, for
  /// as long as it is open.
  bool leaveDraft() {
    final draft = _state.draft;
    if (draft == null) return false;
    if (_isMakingBot) return _keepsBot;
    _set(
      _state.copyWith(making: (null,), draft: draft.touched ? null : (null,)),
    );
    return draft.touched && _keepsBot;
  }

  bool get _keepsBot => _newBot?.holdsOwn ?? true;

  /// The owner begins again. Returns whether they do: a bot that is being made comes all the same.
  bool dropDraft() {
    if (_isMakingBot) return false;
    _set(_state.copyWith(draft: (null,), making: (null,)));
    return true;
  }

  /// Asks for the bot. The service answers a second time under the same id with the same bot, so the
  /// command waits for a connection, and for the app to start again unless [losesOnClosing]. [role]: what it is for, in a
  /// sentence the owner saw. Returns whether it was made.
  bool makeBot({String? role}) {
    final draft = _state.draft;
    if (draft == null || _isMakingBot) return false;
    final command = makeCommand(_state, draft, role);
    if (command == null) return false;
    _make([command]);
    return true;
  }

  /// The app went to the bot that was made.
  void leaveMade() {
    if (_state.making?.status is Accepted) {
      _set(_state.copyWith(making: (null,)));
    }
  }

  bool get _isMakingBot => _state.making?.status is Sending;

  void _restoreNewBot(String? text) {
    final (:draft, :asked) = decodeKept(text);
    _state = _state.copyWith(draft: (draft,));
    _restore<MakeBot>(asked);
  }

  /// What was asked for before the app started again goes again, the same and under the same id.
  void _restore<C extends Command>(KeptAsked? asked) {
    final envelope = _envelopeOf<C>(asked?.text);
    // Written by another version of the app: what was asked for shows in the space, if it was made.
    if (asked == null || envelope == null) return;
    final (:text, :clientId) = asked;
    _texts[envelope.commandId] = text;
    if (clientId == null) {
      _unclaimed.add(envelope.commandId);
    } else {
      _askedAs[envelope.commandId] = clientId;
    }
    _state = sent(_state, envelope);
  }

  /// The device keeps what is filled in, and the exact text of a bot that has no answer yet.
  String? _keptNewBot(ClientState state) {
    final making = state.making;
    final asked = _asked(making?.commandId, making?.status);
    final isKept = state.draft?.touched == true || asked != null;
    return encodeKept((draft: isKept ? state.draft : null, asked: asked));
  }

  /// What the device keeps of a command, while it has no answer.
  KeptAsked? _asked(CommandId? commandId, ActStatus? status) {
    final text = status is Sending ? _texts[commandId] : null;
    return text == null
        ? null
        : (text: text, clientId: _askedAs[commandId] ?? _seenAs);
  }

  // The channel the owner makes, changes or removes

  /// The page of a channel opens. Null: of a new one. It shows what the service still has to answer,
  /// or refused.
  void openChannel(ChannelId? channelId) {
    final of = channelId == null ? null : editable(_state, channelId);
    if ((channelId != null && of == null) || !canMakeChannels(_state)) return;
    final act = _state.channelActs[channelId];
    final isAsked =
        act != null && act.status is! Accepted && act.command is! RemoveChannel;
    _set(
      _state.copyWith(
        channelDraft: (
          isAsked ? askedDraft(of, act.command) : channelDraft(of),
        ),
      ),
    );
  }

  /// The owner changes what they filled in. What the last try came to is over with it. While the
  /// service has it, it stays as it was asked for.
  void changeChannel(ChannelDraft Function(ChannelDraft draft) change) {
    final draft = _state.channelDraft;
    if (draft == null || _isActing(draft)) return;
    _set(
      _state.copyWith(
        channelDraft: (change(draft),),
        channelActs: _state.channelActs.minus(draft.of?.channelId),
      ),
    );
  }

  /// What the owner changed goes back to what the channel is.
  void resetChannel() => changeChannel((draft) => channelDraft(draft.of));

  /// The page closes. Nothing the owner changed is kept. What they asked for stays until they hear of
  /// it: when it is not answered yet or was done, and when the page closed because the service has no
  /// channels to make any more. Returns whether something was lost.
  bool leaveChannel(ChannelId? channelId) {
    final draft = _state.channelDraft;
    if (draft == null || draft.of?.channelId != channelId) return false;
    final act = _state.channelActs[channelId];
    final isToTell =
        act != null && (act.status is! Failed || !canMakeChannels(_state));
    _set(
      _state.copyWith(
        channelDraft: (null,),
        channelActs: isToTell ? null : _state.channelActs.minus(channelId),
      ),
    );
    return !isToTell && isChannelChanged(draft);
  }

  /// Asks for the channel, or for the change. Both wait for a connection: the service does each once
  /// under one id. Returns whether it was asked.
  bool saveChannel() {
    final draft = _state.channelDraft;
    if (draft == null || _isActing(draft)) return false;
    final command = channelCommand(_state, draft);
    if (command == null) return false;
    _make([command]);
    return true;
  }

  /// Removes a channel, for good. Without a connection it fails at once: one that waited would happen
  /// long after the owner asked.
  void removeChannel(ChannelId channelId) {
    if (editable(_state, channelId) == null ||
        _state.channelActs[channelId]?.status is Sending) {
      return;
    }
    final command = RemoveChannel(channelId: channelId);
    if (_isLive) {
      _make([command]);
    } else {
      _set(channelStays(_state, command));
    }
  }

  /// The app said what came of it. What was filled in for it goes too, once it is done.
  void endChannelAct(ChannelId? of) {
    final act = _state.channelActs[of];
    if (act == null || act.status is Sending) return;
    final draft = _state.channelDraft;
    final isDone =
        act.status is Accepted && draft != null && draft.of?.channelId == of;
    _set(
      _state.copyWith(
        channelActs: _state.channelActs.minus(of),
        channelDraft: isDone ? (null,) : null,
      ),
    );
  }

  bool _isActing(ChannelDraft draft) =>
      _state.channelActs[draft.of?.channelId]?.status is Sending;

  // A bot the owner changes, pauses or removes. None of it waits for a connection: see
  // `_isNowOrNever` in reduce.dart.

  /// The page that edits a bot opens, on the bot as it is.
  void openEdit(BotId botId) {
    final bot = botById(_state, botId);
    if (_state.edit?.botId == botId ||
        bot == null ||
        !hasEditPage(_state, bot)) {
      return;
    }
    final read = _state.settings[botId];
    final saving = _state.savings[botId];
    final isSaving = saving != null && isInAir(saving.status);
    _set(
      _state.copyWith(
        // What is being saved shows as it was asked for.
        edit: (
          BotEdit(
            botId,
            isSaving ? changesAsked(saving.command) : const BotChanges(),
          ),
        ),
        savings: isSaving ? null : _state.savings.minus(botId),
        // Another device may have changed how it works, and no event says so.
        settings: read == null
            ? null
            : _state.settings.plus(botId, read.wanted),
      ),
    );
    _pump();
  }

  /// The owner changes the bot on the page. What the last try came to is over with it. While it is
  /// being saved it stays as it was asked for.
  void changeEdit(
    BotChanges Function(Edited edited, double Function() random) change,
  ) {
    final edit = _state.edit;
    final edited = edit == null ? null : editedOf(_state, edit);
    if (edit == null || edited == null || _isSaving(edit.botId)) return;
    final bot = edited.bot;
    final changes = change(edited, _random).over(edit.changes);
    // A text that is again as it was is no change, whatever another device does to it next. A space
    // at its end stays: more may follow.
    final texts = BotChanges(
      name: changes.name == bot.name ? null : changes.name,
      job: changes.job == (bot.job ?? '') ? null : changes.job,
    );
    final real = changesOf(_state, BotEdit(edit.botId, changes));
    _putEdit(
      edit.botId,
      texts.over(real.without(const {BotPart.name, BotPart.job})),
    );
  }

  /// A part of the bot stays as it is.
  void keepPart(BotPart part) {
    final edit = _state.edit;
    if (edit != null) _putEdit(edit.botId, edit.changes.without({part}));
  }

  /// The bot goes back to what it is.
  void dropEdit() {
    final edit = _state.edit;
    if (edit != null) _putEdit(edit.botId, const BotChanges());
  }

  void _putEdit(BotId botId, BotChanges changes) {
    if (_isSaving(botId)) return;
    _set(
      _state.copyWith(
        edit: (BotEdit(botId, changes),),
        savings: _state.savings.minus(botId),
      ),
    );
  }

  /// The owner leaves the page. Returns whether changes were lost: what is being saved is not.
  bool leaveEdit() {
    final edit = _state.edit;
    if (edit == null) return false;
    final isLost = !_isSaving(edit.botId) && !changesOf(_state, edit).isEmpty;
    _set(
      _state.copyWith(
        edit: (null,),
        savings: _state.savings[edit.botId]?.status is Failed
            ? _state.savings.minus(edit.botId)
            : null,
      ),
    );
    return isLost;
  }

  /// How it works is asked for again, after a read that failed.
  void readSettings(BotId botId) {
    final read = _state.settings[botId];
    if (read == null || read.reason == null) return;
    _set(
      _state.copyWith(
        settings: _state.settings.plus(
          botId,
          SettingsRead(settings: read.settings, isStale: read.isStale),
        ),
      ),
    );
    _pump();
  }

  /// Saves all that changed, in one command. Returns whether it was tried: false when something on
  /// the page stops it.
  bool saveEdit() {
    final edit = _state.edit;
    final command = edit == null ? null : editCommand(_state, edit);
    if (command == null || _isSaving(command.botId)) return false;
    final reason = !_isLive
        ? Unheard.noAnswer
        : canSave(_state, command)
        ? null
        : const Rejected(CommandRejectionKnown.notOffered);
    if (reason == null) {
      _make([command]);
    } else {
      _set(
        _state.copyWith(
          savings: _state.savings.plus(
            command.botId,
            Saving(
              commandId: _newCommandId(),
              command: command,
              status: Failed(reason),
            ),
          ),
        ),
      );
    }
    return true;
  }

  /// The app said that the changes were saved, or that they were not to who had left the page.
  void heardSaving(BotId botId) {
    if (_isSaving(botId)) return;
    _set(_state.copyWith(savings: _state.savings.minus(botId)));
  }

  bool _isSaving(BotId botId) => isInAir(_state.savings[botId]?.status);

  /// Pauses the bot, or ends its pause. Does nothing while the last one is on its way.
  void setPaused(BotId botId, {required bool paused}) {
    if (botById(_state, botId) == null ||
        !mayPause(_state) ||
        isInAir(_state.pauses[botId]?.status)) {
      return;
    }
    if (_isLive) {
      _make([paused ? PauseBot(botId: botId) : ResumeBot(botId: botId)]);
    } else {
      _set(
        _state.copyWith(
          pauses: _state.pauses.plus(
            botId,
            Pausing(paused: paused, status: const Failed(Unheard.noAnswer)),
          ),
        ),
      );
    }
  }

  /// The app said what came of the pause.
  void heardPause(BotId botId) {
    if (isInAir(_state.pauses[botId]?.status)) return;
    _set(_state.copyWith(pauses: _state.pauses.minus(botId)));
  }

  /// Removes the bot, for good. Does nothing while that is on its way.
  void removeBot(BotId botId) {
    final bot = botById(_state, botId);
    final removal = _state.botRemovals[botId];
    if (bot == null ||
        !mayRemove(_state, bot) ||
        (removal != null && removal is! Failed)) {
      return;
    }
    if (_isLive) {
      _make([RemoveBot(botId: botId)]);
    } else {
      _set(
        _state.copyWith(
          botRemovals: _state.botRemovals.plus(
            botId,
            const Failed(Unheard.noAnswer),
          ),
        ),
      );
    }
  }

  /// The app said that the bot left, or the owner goes on from a removal that failed.
  void heardRemoval(BotId botId) {
    final removal = _state.botRemovals[botId];
    if (removal == null ||
        (removal is! Failed && botById(_state, botId) != null)) {
      return;
    }
    _set(_state.copyWith(botRemovals: _state.botRemovals.minus(botId)));
  }

  /// Cancels a task, for good. Does nothing while that is on its way.
  void cancelTask(TaskId taskId) {
    final task = _state.tasks[taskId];
    final cancel = _state.tasks.cancels[taskId];
    if (task == null ||
        !isTaskOpen(task) ||
        !hasTasks(_state) ||
        (cancel != null && cancel is! Failed)) {
      return;
    }
    if (_isLive) {
      _make([CancelTask(taskId: taskId)]);
    } else {
      _set(
        _state.copyWith(
          tasks: withCancelOf(
            _state.tasks,
            taskId,
            const Failed(Unheard.noAnswer),
          ),
        ),
      );
    }
  }

  /// The app said what came of cancelling a task, or the owner goes on from one that failed.
  void heardCancel(TaskId taskId) {
    final cancels = _state.tasks.cancels;
    if (cancels[taskId] == null || isInAir(cancels[taskId])) return;
    _set(
      _state.copyWith(
        tasks: _state.tasks.copyWith(cancels: cancels.minus(taskId)),
      ),
    );
  }

  // The routines. What came of each act is in `state.routines.acts`, until [heardRoutineAct].

  /// Creates a routine. It waits for a connection: the service does it once under one id. Returns
  /// whether it was asked.
  bool createRoutine(RoutinePlan plan) =>
      _askRoutine(CreateRoutine(plan: _wellFormedPlan(plan)));

  /// Puts another plan in the place of the one the owner saw, which was [revision]. As every act on
  /// a routine that is there, it does not wait for a connection, and returns whether it was asked.
  bool changeRoutine(RoutineId routineId, int revision, RoutinePlan plan) =>
      _askRoutine(
        ChangeRoutine(
          routineId: routineId,
          revision: revision,
          plan: _wellFormedPlan(plan),
        ),
      );

  bool pauseRoutine(RoutineId routineId) =>
      _askRoutine(PauseRoutine(routineId: routineId));
  bool resumeRoutine(RoutineId routineId) =>
      _askRoutine(ResumeRoutine(routineId: routineId));

  /// Runs it once, now, unless a run of it waits or goes on.
  bool runRoutine(RoutineId routineId) =>
      _askRoutine(RunRoutine(routineId: routineId));
  bool removeRoutine(RoutineId routineId) =>
      _askRoutine(RemoveRoutine(routineId: routineId));

  bool _askRoutine(Command command) {
    final routines = _state.routines;
    final id = routineOf(command)!.$1;
    final routine = id == null ? null : routines[id];
    if (!hasRoutines(_state) ||
        isInAir(routines.acts[id]?.status) ||
        id != null && routine == null ||
        command is RunRoutine && openRunOf(routine!) != null) {
      return false;
    }
    if (_isLive || id == null) {
      _make([command]);
    } else {
      _set(
        _state.copyWith(routines: withRoutineAsked(routines, null, command)),
      );
    }
    return true;
  }

  static RoutinePlan _wellFormedPlan(RoutinePlan plan) => RoutinePlan(
    name: wellFormed(plan.name).trim(),
    text: wellFormed(plan.text).trim(),
    botId: plan.botId,
    channelId: plan.channelId,
    schedule: plan.schedule,
  );

  /// The app said what came of the last act on a routine. Null: on a new one.
  void heardRoutineAct(RoutineId? routineId) {
    final acts = _state.routines.acts;
    if (acts[routineId] == null || isInAir(acts[routineId]!.status)) return;
    _set(
      _state.copyWith(
        routines: _state.routines.copyWith(acts: acts.minus(routineId)),
      ),
    );
  }

  /// The owner saw the notice that another device wrote a routine.
  void dismissRoutineNotice(RoutineId routineId, RoutineNoticeId noticeId) {
    if (!hasRoutines(_state) ||
        _reading((c) => c is DismissRoutineNotice && c.noticeId == noticeId)) {
      return;
    }
    _make([DismissRoutineNotice(routineId: routineId, noticeId: noticeId)]);
  }

  /// Reads the bots that were removed before those held.
  void readOlderRemoved() {
    if (!_state.olderRemoved ||
        !offers(_state, AbilityKnown.removeBots) ||
        _reading((c) => c is ReadRemovedBots)) {
      return;
    }
    _make([ReadRemovedBots(before: _state.removedBots?.firstOrNull?.botId)]);
  }

  bool get _isLive => _state.status == ConnectionStatus.live;

  // The state

  /// [soon]: the listeners hear of it with whatever else arrives in the next [publishEveryMs]. [byOwner]:
  /// the owner typed or pressed here, so what is kept of it takes the place of another copy's draft.
  void _set(ClientState state, {bool soon = false, bool byOwner = false}) {
    final before = _state;
    if (identical(state, before)) return;
    if (!identical(state.requests, before.requests)) {
      for (final MapEntry(key: id, value: answer) in before.answers.entries) {
        // The answered request leaves, and what is below it moves up.
        if (answer.status is! Failed &&
            !state.requests.any((r) => r.requestId == id)) {
          _guard(id);
        }
      }
    }
    _state = state;
    _keep(before, byOwner: byOwner);
    _setLinkTimer(before);
    _setChangeTimer(before);
    _setLostTimer();
    if (soon && _publishMs > 0) {
      _publishing ??= _setTimer(_publish, _publishMs);
    } else {
      _publish();
    }
  }

  /// What the device keeps of the state, when it changed.
  void _keep(ClientState before, {required bool byOwner}) {
    final act = _state.channelActs[null];
    if (!identical(act, before.channelActs[null])) {
      _newChannel?.keep(
        encodeKeptChannel(_asked(act?.commandId, act?.status)),
        byOwner: byOwner,
      );
    }
    if (!identical(_state.draft, before.draft) ||
        !identical(_state.making, before.making)) {
      _newBot?.keep(_keptNewBot(_state), byOwner: byOwner);
    }
    final removed = _state.removed;
    if (!identical(removed, before.removed) &&
        !(removed.isEmpty && before.removed.isEmpty)) {
      _removed?.write(removed.isEmpty ? null : writeRemoved(removed));
    }
    if (!identical(_state.update.seen, before.update.seen)) {
      _updatesSeen?.write(writeSeen(_state.update.seen));
    }
  }

  void _setLinkTimer(ClientState before) {
    int? endsAt(DeviceLink? of) => of is LinkOpen ? of.endsAt : null;
    final ends = endsAt(_state.link);
    if (ends == endsAt(before.link)) return;
    _linkTimer?.call();
    _linkTimer = ends == null
        ? null
        : _setTimer(
            () => _set(linkTimeOver(_state)),
            math.max(0, ends - _now()),
          );
  }

  /// Tells when the change of version takes longer than it should.
  void _setChangeTimer(ClientState before) {
    final update = _state.update;
    if (identical(update.now, before.update.now)) return;
    _changeTimer?.call();
    _changeTimer = !isChanging(_state) || update.isLate
        ? null
        : _setTimer(
            () => _setUpdate(_state.update.copyWith(isLate: true)),
            math.max(0, update.since + changeLateMs - _now()),
          );
  }

  void _setLostTimer() {
    final at = nextLostAt(_state, _now());
    if (at == _lostAnswers?.at) return;
    _lostAnswers?.cancel();
    _lostAnswers = at == null
        ? null
        : (
            at: at,
            cancel: _setTimer(() {
              _set(settled(lostTimeOver(_state, _now()), _now()));
              _pump();
            }, at - _now()),
          );
  }

  void _publish() {
    _publishing?.call();
    _publishing = null;
    _store.publish(_state);
    for (final listener in _listeners.toList()) {
      listener();
    }
  }
}

/// The link that opened the app. [isSent]: a request with it went out. [timesIn]: how often the
/// service said that it let this device in. [name]: what the owner called this device, once they did.
final class _HeldLink {
  const _HeldLink(
    this.link, {
    this.isSent = false,
    this.timesIn = 0,
    this.name,
  });
  final Link link;
  final bool isSent;
  final int timesIn;
  final String? name;

  _HeldLink now({bool? isSent, int? timesIn, String? name}) => _HeldLink(
    link,
    isSent: isSent ?? this.isSent,
    timesIn: timesIn ?? this.timesIn,
    name: name ?? this.name,
  );
}

final class _Guard {
  _Guard(this.requestId, this.until);
  final BotRequestId requestId;
  final int until;
  bool isOver = false;
  late final Cancel cancel;
}

CommandId _drawnId() {
  final random = math.Random.secure();
  return CommandId(
    [
      for (var i = 0; i < 16; i++)
        random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ].join(),
  );
}

Cancel _defaultTimer(void Function() run, int ms) =>
    Timer(Duration(milliseconds: ms), run).cancel;

int Function() _monotonic() {
  final watch = Stopwatch()..start();
  return () => watch.elapsedMilliseconds;
}

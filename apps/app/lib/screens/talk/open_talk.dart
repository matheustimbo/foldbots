import 'dart:async';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/display.dart';
import '../../ui/toast.dart';
import '../../words/words.dart';
import 'announcer.dart';
import 'draft.dart';
import 'facts.dart';
import 'lock.dart';
import 'log.dart';
import 'memory.dart';
import 'talk_motion.dart';

/// How long the owner is told why a press did nothing.
const _tells = Duration(milliseconds: 2500);

/// What became of a text: how many messages it went as, or why it stays in the field.
sealed class Sent {
  const Sent();
}

final class Went extends Sent {
  const Went(this.parts);
  final int parts;
}

final class Held extends Sent {
  const Held(this.why);

  /// Empty: something else on screen says it.
  final String why;
}

/// One conversation while it is on screen: what its header, its log, its letters and its field share.
final class OpenTalk {
  OpenTalk({
    required this.shown,
    required this.channelId,
    required this.memory,
    required this.toaster,
    required this.motion,
  }) {
    motion.isSame = _isSame;
    final requests = requestsIn(state, channelId);
    // What is there when the conversation opens is open. What comes later is closed until the owner opens it.
    opened = ValueNotifier({for (final request in requests) request.requestId});
    _alone = requests.length == 1 ? requests.single.requestId : null;
    lock.clock = shown.client.clock;
    log.laidOut.addListener(_look);
    shown.addListener(_heard);
    _heard();
  }

  /// The owner is in it, and does not only look at it below another page: what is new counts as read from now on.
  void come() {
    _release = client.show(channelId);
    _told = null;
    _heard();
  }

  /// The profile is over it: nothing in it is seen, and what waits in it locks its answers again as the owner is back.
  bool get isBehind => _isBehind;
  bool _isBehind = false;
  set isBehind(bool isBehind) {
    if (isBehind == _isBehind) return;
    _isBehind = isBehind;
    _look();
    if (isBehind) return;
    _told = null;
    _heard();
  }

  final Shown shown;
  final ChannelId channelId;
  final TalkMemory memory;
  final Toaster toaster;

  /// Kept by who shows the conversation.
  final TalkMotion motion;

  /// A message that the service took has another id than it had on its way.
  bool _isSame(Object id, Object sent) =>
      id == sent ||
      id is MessageId &&
          id == shownHistory(state, channelId)?.messages.lastOrNull?.messageId &&
          !outgoingTexts(state, channelId).any((text) => text.id == sent);
  Cancel? _release;

  ClientState get state => shown.state;
  FoldClient get client => shown.client;

  late final log = TalkLog(
    onOlder: _older,
    onSeen: (id) {
      if (_release != null && !_isBehind) client.markRead(channelId, id);
    },
  );
  late final lock = LetterLock(onRefused: () => tell(t.refused.steadying));
  late final draft = TalkDraft(
    memory.drafts,
    channelId,
    offered: _offered,
    answered: (requestId) => answeredHere(state, ended(state), requestId),
  );
  List<Photo> get photos => memory.photos.putIfAbsent(channelId, () => []);
  final field = FocusNode(debugLabel: 'the field of a conversation');
  final title = FocusNode(debugLabel: 'the title of a conversation', skipTraversal: true);
  final logFocus = FocusNode(debugLabel: 'the log of a conversation');
  final announcer = Announcer();

  /// The box that the letters are measured in: a page that slides in moves none of them.
  final box = GlobalKey();

  /// Why a press did nothing, for as long as the owner is told.
  final refused = ValueNotifier<String?>(null);
  Timer? _telling;
  void tell(String why) {
    _telling?.cancel();
    refused.value = why;
    _telling = Timer(_tells, () => refused.value = null);
  }

  // The letters

  late final ValueNotifier<Set<BotRequestId>> opened;

  /// The letter that the owner just opened: the button that did it is gone, and the focus goes to the letter.
  BotRequestId? lastOpened;

  final _letters = <BotRequestId, GlobalKey>{};
  final _pictures = <BotRequestId, GlobalKey>{};
  final _nodes = <BotRequestId, FocusNode>{};
  final _buttons = <BotRequestId, FocusNode>{};

  /// On a letter that waits, open or closed.
  GlobalKey letterKey(BotRequestId id) => _letters[id] ??= GlobalKey();

  /// On what the owner sees of an open letter, for its picture.
  GlobalKey pictureKey(BotRequestId id) => _pictures[id] ??= GlobalKey();
  FocusNode letterFocus(BotRequestId id) => _nodes[id] ??= FocusNode(debugLabel: 'a letter', skipTraversal: true);
  FocusNode closedFocus(BotRequestId id) => _buttons[id] ??= FocusNode(debugLabel: 'a closed letter');

  void open(BotRequestId requestId) {
    lastOpened = requestId;
    log.toLetter(requestId);
    opened.value = {...opened.value, requestId};
  }

  void _look() {
    if (_isBehind) return lock.look(const {});
    final around = box.currentContext?.findRenderObject();
    if (around is! RenderBox || !around.attached) return;
    final by = log.scrolledByOwner;
    lock.look({
      for (final MapEntry(key: id, value: key) in _letters.entries)
        if (key.currentContext?.findRenderObject() case final RenderBox box when box.attached && box.hasSize)
          '${opened.value.contains(id) ? '' : 'closed '}${id.value}': MatrixUtils.transformRect(
            box.getTransformTo(around),
            Offset.zero & box.size,
          ).translate(0, -by),
    });
  }

  // The field

  /// How each request on screen takes a text: null when it went, or why it did not.
  final _answers = <BotRequestId, String? Function(String text)>{};
  void takes(BotRequestId id, String? Function(String text) answer) => _answers[id] = answer;
  void takesNoMore(BotRequestId id, String? Function(String text) answer) {
    if (_answers[id] == answer) _answers.remove(id);
  }

  /// The field starts on the only request of the conversation, when it takes words. One that comes later does not get it.
  BotRequestId? _alone;
  Destination _offered() {
    final alone = _alone;
    if (alone == null) return const ToTalk();
    final request = state.requests.where((request) => request.requestId == alone).firstOrNull;
    return offeredAnswer(state, request) ?? const ToTalk();
  }

  /// The owner chose this letter: what they write in the field answers it.
  void answerInWords(AnswerTo to) {
    log.makeRoom();
    draft.point(to);
    field.requestFocus();
  }

  /// Has only these answer from now on, as a tap on their faces does. The field says how while it is there.
  void Function(List<BotId> bots)? choose;

  /// Writes it in the field for the owner to send, after what they wrote there already. An answer that they write to a
  /// request stays as it is, and goes where it went.
  void suggest(Asks asks) {
    field.requestFocus();
    if (draft.to is AnswerTo && !isBlank(draft.text)) return;
    draft.point(const ToTalk());
    if (asks.only case final only?) choose?.call([only]);
    final text = asks.text;
    if (!draft.text.contains(text)) draft.write(isBlank(draft.text) ? text : '${draft.text} $text');
  }

  /// Only the bots in [to] answer. Null: all of them.
  Sent post(String text, {List<BotId>? to, List<AttachmentRef> attachments = const []}) {
    if (isChanging(state)) {
      toaster.say(t.update.cannotSend);
      return const Held('');
    }
    final bot = botOf(state, channelId);
    if (heldBack(state, bot, channelId)?.isFull ?? false) {
      toaster.say(t.held.notSent);
      return const Held('');
    }
    log.toEnd();
    var parts = 0;
    motion.sends(() {
      final ids = client.postMessage(channelId, text, to: to, attachments: attachments);
      parts = ids.length;
      return ids.lastOrNull;
    });
    if (bot != null && isWithoutFolder(bot) && parts > 0) toaster.say(t.noFolder.waits);
    return Went(parts);
  }

  Sent answer(String text, AnswerTo to) {
    final answer = _answers[to.requestId];
    final why = answer == null ? t.conversation.answerAgain : answer(text);
    if (why != null) return Held(why);
    log.toEnd();
    return const Went(1);
  }

  // What happens

  /// The bot did not answer for [silentMs].
  final isSilent = ValueNotifier(false);
  int? _silentSince;
  Timer? _silence;

  EndedLines _ended = const {};
  (MessageOrder?, bool?, List<WatchedEnd>, EndedPage?)? _endedOf;

  /// The requests that ended, by the message that each one's line goes after. It reads every message, so it is kept.
  EndedLines ended(ClientState state) {
    final shown = shownHistory(state, channelId);
    final of = (shown?.order, shown?.hasOlder, state.ended, state.endedPages[channelId]);
    final was = _endedOf;
    if (was == null ||
        !identical(was.$1, of.$1) ||
        was.$2 != of.$2 ||
        !identical(was.$3, of.$3) ||
        !identical(was.$4, of.$4)) {
      _endedOf = of;
      _ended = endedLines(state, channelId);
    }
    return _ended;
  }

  Map<MessageId?, List<Task>> _taskEnds = const {};
  (MessageOrder?, bool?, HeldTasks)? _taskEndsOf;

  /// The tasks that ended, by the message that each one's line goes after, kept as [ended] is.
  Map<MessageId?, List<Task>> taskEnds(ClientState state) {
    if (!hasTasks(state)) return const {};
    final shown = shownHistory(state, channelId);
    final was = _taskEndsOf;
    if (was == null ||
        !identical(was.$1, shown?.order) ||
        was.$2 != shown?.hasOlder ||
        !identical(was.$3, state.tasks)) {
      _taskEndsOf = (shown?.order, shown?.hasOlder, state.tasks);
      _taskEnds = taskLines(state, channelId);
    }
    return _taskEnds;
  }

  (List<BotRequestId>, MessageId?, bool)? _told;
  bool _gone = false;

  void _heard() {
    if (_gone) return;
    final state = this.state;
    final requests = requestsIn(state, channelId);
    final history = shownHistory(state, channelId);
    if (requests.any((request) => request.requestId != _alone)) _alone = null;
    _letters.removeWhere((id, _) => !requests.any((request) => request.requestId == id));
    _tellLog(state, requests, history);
    announcer.look(state, isRead: history != null, last: history?.messages.lastOrNull, requests: requests);
    _watchSilence(state);
    _takeBack(state);
  }

  void _tellLog(ClientState state, List<RequestSummary> requests, History? history) {
    final ids = [for (final request in requests) request.requestId];
    final newest = _newestOfBot(history);
    final hasUnread = (talkIn(state, channelId)?.unread ?? 0) > 0;
    final told = _told;
    if (told != null && told.$2 == newest && told.$3 == hasUnread && _sameIds(told.$1, ids)) return;
    _told = (ids, newest, hasUnread);
    log.tell(requests: ids, newest: newest, hasUnread: hasUnread);
  }

  static MessageId? _newestOfBot(History? history) {
    final messages = history?.messages ?? const [];
    for (var at = messages.length - 1; at >= 0; at--) {
      if (messages[at].author is BotAuthor) return messages[at].messageId;
    }
    return null;
  }

  static bool _sameIds(List<BotRequestId> a, List<BotRequestId> b) =>
      a.length == b.length && Iterable<int>.generate(a.length).every((at) => a[at] == b[at]);

  void _watchSilence(ClientState state) {
    final bot = botOf(state, channelId);
    final since = bot == null ? null : silentSince(state, bot, channelId);
    if (since == _silentSince) return;
    _silentSince = since;
    _silence?.cancel();
    isSilent.value = false;
    if (since == null) return;
    final left = since + silentMs - client.serviceNow();
    if (left <= 0) {
      isSilent.value = true;
    } else {
      _silence = Timer(Duration(milliseconds: left), () => isSilent.value = true);
    }
  }

  /// The text that a bot with too many waiting did not take goes back to the field: there is nothing to do about it here.
  void _takeBack(ClientState state) {
    final bot = botOf(state, channelId);
    if (_release == null || bot == null || removedIn(state, channelId) != null) return;
    final back = outgoingTexts(
      state,
      channelId,
    ).where((text) => text.status == const Failed(Rejected(CommandRejectionKnown.waitingFull))).firstOrNull;
    if (back == null) return;
    // The state is on its way to whoever listens: a command waits for it to be there.
    scheduleMicrotask(() {
      if (_gone) return;
      final text = client.takeBack(back.id);
      if (text.isEmpty) return;
      draft.write(isBlank(draft.text) ? text : '$text ${draft.text}');
      // Over the field it says why, when the owner can do something about it.
      toaster.say(heldBack(this.state, bot, channelId) == null ? t.held.tooMany : t.held.notSent);
    });
  }

  void _older() {
    final history = shownHistory(state, channelId);
    if (history != null && history.hasOlder && !state.pageRefusals.containsKey(channelId)) client.readOlder(channelId);
  }

  void toNews() {
    log.toNews();
    // The sign they pressed is gone.
    final last = requestsIn(state, channelId).lastOrNull;
    if (last == null || !isOpenIn(state, last.requestId)) return logFocus.requestFocus();
    (opened.value.contains(last.requestId) ? letterFocus(last.requestId) : closedFocus(last.requestId)).requestFocus();
  }

  void dispose() {
    _gone = true;
    _release?.call();
    shown.removeListener(_heard);
    _telling?.cancel();
    _silence?.cancel();
    log.laidOut.removeListener(_look);
    log.dispose();
    lock.dispose();
    draft.dispose();
    announcer.dispose();
    refused.dispose();
    opened.dispose();
    isSilent.dispose();
    for (final node in [field, title, logFocus, ..._nodes.values, ..._buttons.values]) {
      node.dispose();
    }
  }
}

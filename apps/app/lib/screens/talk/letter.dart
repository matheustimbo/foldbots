import 'dart:convert';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/answer.dart';
import '../../ui/avatar.dart';
import '../../ui/card.dart';
import '../../ui/folded.dart';
import '../../ui/icon.dart';
import '../../ui/peek.dart';
import '../../ui/said.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';
import 'answers.dart';
import 'boxes.dart';
import 'facts.dart';
import 'filled.dart';
import 'lock.dart';
import 'log.dart';
import 'memory.dart';
import 'message_row.dart';
import 'open_talk.dart';
import 'request_detail.dart';
import 'seen.dart';

// What a bot needs of the owner, as a letter in the conversation: `Letter.tsx`. The question in large type, all of what
// it asks, and the answers, of equal weight. Only an answer the bot recommends stands out, and an approval never does.
// An approval is offered only under the whole of what it approves.

/// Above this many characters the question takes the smaller type: the large one would fill a phone.
const _largeQuestion = 140;

const _side = EdgeInsets.symmetric(horizontal: 18);

bool _isStopped(Bot bot) => bot.activity == BotActivityKnown.error;

/// The colours of what is under it: in a channel, of the bot that asks. In a bot's own conversation they are already so.
class _Dress extends StatelessWidget {
  const _Dress(this.bot, {required this.inChannel, required this.child});
  final Bot? bot;
  final bool inChannel;
  final Widget child;

  @override
  Widget build(BuildContext context) => switch (bot) {
    final bot? when inChannel => TalkGround(paint: paintOf(bot.look), child: child),
    _ => child,
  };
}

/// The sheet of a letter, no taller than the log: then it scrolls inside itself.
class _Sheet extends StatelessWidget {
  const _Sheet({required this.label, required this.child, this.isStopped = false});
  final String label;
  final bool isStopped;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: label,
      child: Padding(
        padding: const EdgeInsets.only(top: 4),
        child: Align(
          alignment: Alignment.centerLeft,
          heightFactor: 1,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: Sizes.letterMax),
            child: Folded(
              color: talk.balloon,
              line: talk.border,
              flap: isStopped ? SignColors.stopped : talk.fold,
              child: SizedBox(width: double.infinity, child: child),
            ),
          ),
        ),
      ),
    );
  }
}

class _Head extends StatelessWidget {
  const _Head({required this.pic, required this.says, this.time, this.isStopped = false});
  final Pic pic;
  final InlineSpan says;
  final Timestamp? time;
  final bool isStopped;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final color = isStopped ? context.fold.color.stoppedTalk : talk.letterTitle;
    return Padding(
      padding: const EdgeInsets.only(right: 8),
      child: CustomPaint(
        painter: DashedUnder(talk.border),
        child: Padding(
          padding: const EdgeInsets.only(bottom: 12),
          child: Row(
            spacing: 7,
            children: [
              PicIcon(pic, size: 17, stroke: 1.9, color: color),
              Expanded(
                child: Text.rich(says, style: TextStyles.noteStrong.copyWith(color: color)),
              ),
              if (time case final time?)
                Now((context, now) => Text(agoTime(time, now), style: TextStyles.note.copyWith(color: talk.support))),
            ],
          ),
        ),
      ),
    );
  }
}

/// Who asks, or that the task stopped, and who then.
String _fromText(Bot bot, {required bool stopped, required bool named}) =>
    [stopped ? t.request.stopped : t.request.from, if (!stopped || named) spokenName(bot)].join(' ');

InlineSpan _from(Bot bot, {required bool stopped, required bool named}) => TextSpan(
  text: stopped ? t.request.stopped : t.request.from,
  children: [
    if (!stopped || named) ...[
      TextSpan(text: ' ${isolate(calledBy(bot))}'),
      if (bot.job != null) ...[
        const TextSpan(text: ' ', style: TextStyle(letterSpacing: 3)),
        TextSpan(text: isolate(bot.name), style: TextStyles.note),
      ],
    ],
  ],
);

class _Title extends StatelessWidget {
  const _Title(this.text);
  final String text;

  @override
  Widget build(BuildContext context) {
    final style = codePoints(text) > _largeQuestion ? TextStyles.answered : TextStyles.question;
    return Semantics(
      header: true,
      child: Said(text, style: style.copyWith(color: context.fold.color.text)),
    );
  }
}

/// A letter that waits, or whose answer is on its way.
class Letter extends StatelessWidget {
  const Letter({required this.talk, required this.request, required this.inChannel, super.key});
  final OpenTalk talk;
  final RequestSummary request;
  final bool inChannel;

  @override
  Widget build(BuildContext context) => Select(
    (state) => (bot: botById(state, request.botId), answer: state.answers[request.requestId]),
    same: (a, b) => identical(a.bot, b.bot) && identical(a.answer, b.answer),
    builder: (context, of, _) => switch (of.bot) {
      null => const SizedBox.shrink(),
      final bot => _Letter(talk: talk, request: request, bot: bot, answer: of.answer, inChannel: inChannel),
    },
  );
}

class _Letter extends StatefulWidget {
  const _Letter({
    required this.talk,
    required this.request,
    required this.bot,
    required this.answer,
    required this.inChannel,
  });
  final OpenTalk talk;
  final RequestSummary request;
  final Bot bot;
  final Answer? answer;
  final bool inChannel;

  bool get isAnswered => answer != null && answer!.status is! Failed;

  @override
  State<_Letter> createState() => _LetterState();
}

/// The focus is nowhere: what had it is gone.
bool focusIsLost() => FocusManager.instance.primaryFocus is FocusScopeNode?;

class _LetterState extends State<_Letter> {
  FocusNode get _focus => widget.talk.letterFocus(widget.request.requestId);

  void _afterFrame(VoidCallback then) => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) then();
  });

  @override
  void initState() {
    super.initState();
    if (widget.talk.lastOpened == widget.request.requestId) _afterFrame(_focus.requestFocus);
  }

  @override
  void didUpdateWidget(_Letter old) {
    super.didUpdateWidget(old);
    // Answering removes the buttons. When that leaves the focus nowhere, it goes to the letter, which now says where the
    // answer stands.
    if (widget.isAnswered && !old.isAnswered) {
      _afterFrame(() {
        if (focusIsLost()) _focus.requestFocus();
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final _Letter(:talk, :request, :bot, :answer, :isAnswered, :inChannel) = widget;
    final requestId = request.requestId;
    final stopped = _isStopped(bot);
    final reply = answer?.reply;
    final words = reply == null ? null : replyText(reply);
    final only = onlyQuestion(readOf(talk.state, requestId)) != null;
    final Widget sheet;
    if (isAnswered) {
      sheet = _Shrunk(
        head: answer!.status is Sending ? t.request.sending : t.request.accepted,
        isAnswered: true,
        request: request,
        memory: talk.memory,
        isLive: true,
      );
    } else {
      sheet = LogLetter(
        key: talk.letterKey(requestId),
        log: talk.log,
        requestId: requestId,
        child: _Sheet(
          label: '${_fromText(bot, stopped: stopped, named: inChannel)}. ${questionOf(request)}',
          isStopped: stopped,
          child: _Ask(
            talk: talk,
            request: request,
            bot: bot,
            answer: answer,
            head: _Head(
              pic: stopped ? Pic.stop : Pic.letter,
              says: _from(bot, stopped: stopped, named: inChannel),
              time: request.openedAt,
              isStopped: stopped,
            ),
          ),
        ),
      );
    }
    return _Dress(
      bot,
      inChannel: inChannel,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Sizes.talkGap,
        children: [
          Focus(focusNode: _focus, child: sheet),
          if (words != null && isAnswered) OwnBalloon(words),
          // One the service refused stays only when it left the conversation's field: a letter keeps its own.
          if (words != null && !isAnswered && only && _isTyped(reply)) OwnBalloon(words, isFailed: true),
        ],
      ),
    );
  }

  static bool _isTyped(RequestReply? reply) => switch (reply) {
    Replies(:final replies) => replies.any((each) => each.ownWords != null),
    _ => false,
  };
}

/// A request that arrived while the owner had the conversation open: who asks, and what, and a button that opens it. Its
/// answers are not there, so none is under a finger that was on its way to something else.
class ClosedLetter extends StatelessWidget {
  const ClosedLetter({required this.talk, required this.request, required this.inChannel, super.key});
  final OpenTalk talk;
  final RequestSummary request;
  final bool inChannel;

  @override
  Widget build(BuildContext context) => Select(
    (state) => botById(state, request.botId),
    builder: (context, bot, _) {
      if (bot == null) return const SizedBox.shrink();
      final stopped = _isStopped(bot);
      final question = questionOf(request);
      final from = _fromText(bot, stopped: stopped, named: inChannel);
      return _Dress(
        bot,
        inChannel: inChannel,
        child: Builder(
          builder: (context) {
            final text = context.fold.color.text;
            final color = stopped ? context.fold.color.stoppedTalk : context.talk.letterTitle;
            return KeyedSubtree(
              key: talk.letterKey(request.requestId),
              child: _Sheet(
                label: '$from. $question',
                isStopped: stopped,
                child: LockGate(
                  lock: talk.lock,
                  child: LetterPress(
                    lock: talk.lock,
                    expanded: false,
                    focusNode: talk.closedFocus(request.requestId),
                    radius: const BorderRadius.all(Radius.circular(Sizes.letterRadius)),
                    onPress: () => talk.open(request.requestId),
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(minHeight: Sizes.answer),
                      child: Padding(
                        padding: const EdgeInsets.fromLTRB(18, 12, 22, 12),
                        child: Row(
                          spacing: 7,
                          children: [
                            PicIcon(stopped ? Pic.stop : Pic.letter, size: 17, stroke: 1.9, color: color),
                            Expanded(
                              child: Text.rich(
                                TextSpan(
                                  style: TextStyles.noteStrong.copyWith(color: color),
                                  children: [
                                    _from(bot, stopped: stopped, named: inChannel),
                                    TextSpan(
                                      text: ' ${isolate(question)}',
                                      style: TextStyles.strong.copyWith(color: text),
                                    ),
                                  ],
                                ),
                              ),
                            ),
                            Text(t.request.open, style: TextStyles.hintStrong.copyWith(color: text)),
                            PicIcon(Pic.chevronDown, size: 16, stroke: 2.4, color: text),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            );
          },
        ),
      );
    },
  );
}

/// A letter that no longer waits: one line on what became of it, and the question.
class _Shrunk extends StatelessWidget {
  const _Shrunk({
    required this.head,
    required this.isAnswered,
    required this.request,
    required this.memory,
    required this.isLive,
  });
  final String head;
  final bool isAnswered;
  final RequestSummary request;
  final TalkMemory memory;

  /// It is news.
  final bool isLive;

  @override
  Widget build(BuildContext context) {
    final given = memory.given[request.requestId];
    final question = given?.question ?? questionOf(request);
    return _Sheet(
      label: '$head. $question',
      child: Semantics(
        container: true,
        explicitChildNodes: true,
        liveRegion: isLive,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(18, 16, 18, 15),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: 11,
            children: [
              _Head(
                pic: isAnswered ? Pic.check : Pic.letter,
                says: TextSpan(text: head),
                time: isAnswered ? given?.at : null,
              ),
              Semantics(
                header: true,
                child: Said(question, style: TextStyles.answered.copyWith(color: context.fold.color.text)),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Where the bot asked: how the request ended, and what it was. It is news only when it ended just now.
class EndedLetter extends StatefulWidget {
  const EndedLetter({required this.talk, required this.ended, required this.inChannel, super.key});
  final OpenTalk talk;
  final EndedLine ended;
  final bool inChannel;

  @override
  State<EndedLetter> createState() => _EndedLetterState();
}

class _EndedLetterState extends State<EndedLetter> {
  final _focus = FocusNode(debugLabel: 'a letter that ended', skipTraversal: true);
  late final bool _mine = isMine(widget.ended.resolution, widget.talk.state.clientId);

  @override
  void initState() {
    super.initState();
    if (!widget.ended.watched || !_mine) return;
    // The letter that the owner answered is gone. When it held the focus, the focus comes here.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted && focusIsLost()) _focus.requestFocus();
    });
  }

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final EndedLetter(:talk, :ended, :inChannel) = widget;
    final (:head, :answered, :words) = endedText(ended.resolution, talk.state.clientId);
    final said = _mine ? talk.memory.given[ended.request.requestId]?.words ?? words : words;
    return Select(
      (state) => switch (botById(state, ended.request.botId)) {
        null => null,
        final bot => paintOf(bot.look),
      },
      builder: (context, paint, child) => paint != null && inChannel ? TalkGround(paint: paint, child: child!) : child!,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Sizes.talkGap,
        children: [
          Focus(
            focusNode: _focus,
            child: _Shrunk(
              head: head,
              isAnswered: answered,
              request: ended.request,
              memory: talk.memory,
              isLive: ended.watched,
            ),
          ),
          if (said != null) OwnBalloon(said),
        ],
      ),
    );
  }
}

/// A bot that stopped and asks nothing. What it does next, the owner writes.
class StoppedLetter extends StatelessWidget {
  const StoppedLetter({super.key});

  @override
  Widget build(BuildContext context) => _Sheet(
    label: '${t.request.stopped}. ${t.stopped.title}',
    isStopped: true,
    child: Padding(
      padding: const EdgeInsets.fromLTRB(18, 16, 18, 18),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _Head(
            pic: Pic.stop,
            says: TextSpan(text: t.request.stopped),
            isStopped: true,
          ),
          const SizedBox(height: 13),
          _Title(t.stopped.title),
          const SizedBox(height: 8),
          Text(t.stopped.next, style: TextStyles.body),
        ],
      ),
    ),
  );
}

typedef _Read = ({RequestDetailRead? fresh, BotRequest? request, Reason? refusal, bool isLive, bool isChanging});

/// The whole request, read from the service while this is on screen, and under it the answers it takes. The detail
/// scrolls in its own region, before the answers in reading and keyboard order; an approval stays off until all of it
/// was on screen since this read.
class _Ask extends StatefulWidget {
  const _Ask({required this.talk, required this.request, required this.bot, required this.answer, required this.head});
  final OpenTalk talk;
  final RequestSummary request;
  final Bot bot;
  final Answer? answer;
  final Widget head;

  @override
  State<_Ask> createState() => _AskState();
}

class _AskState extends State<_Ask> {
  OpenTalk get _talk => widget.talk;
  BotRequestId get _id => widget.request.requestId;
  Cancel? _release;
  final _seen = SeenWhole();
  final _scroll = ScrollController();
  final _noteButton = FocusNode(debugLabel: 'the button of a note');
  final _firsts = <int, FocusNode>{};

  // It outlives the letter: the owner may leave the conversation and come back to it.
  late Filled _filled = _talk.memory.filled[_id] ?? const Filled();

  /// The request as it is drawn, and all of it in one text.
  BotRequest? _request;
  String _about = '';

  @override
  void initState() {
    super.initState();
    onceHere(() => _release = _talk.client.showRequest(_id));
    _talk.takes(_id, _answerFromField);
  }

  @override
  void dispose() {
    _talk.takesNoMore(_id, _answerFromField);
    _release?.call();
    _seen.dispose();
    _scroll.dispose();
    _noteButton.dispose();
    for (final node in _firsts.values) {
      node.dispose();
    }
    super.dispose();
  }

  void _fill(Filled filled) {
    _talk.memory.filled[_id] = filled;
    setState(() => _filled = filled);
  }

  List<Question> get _questions => switch (_request?.detail) {
    Questions(:final questions) => questions,
    _ => const [],
  };

  String get _question {
    final only = onlyQuestion(_request);
    return only == null ? questionOf(widget.request) : inFull(only.prompt);
  }

  /// What an approval still waits for.
  String _waiting(ClientState state) {
    if (isChanging(state)) return t.update.cannotAnswer;
    final asks = _questions.isNotEmpty;
    if (state.status != ConnectionStatus.live) return asks ? t.request.offlineReply : t.request.offline;
    if (state.details.containsKey(_id)) return asks ? t.request.answerToEnd : t.request.readToEnd;
    final refusal = state.requestRefusals[_id];
    return refusal == null ? t.request.loading : t.request.notRead(whyNot(refusal));
  }

  bool _send(Choice choice) {
    final client = _talk.client;
    if (isChanging(client.state)) {
      _talk.toaster.say(t.update.cannotAnswer);
      return false;
    }
    final question = _question;
    if (!client.answer(_id, choice, pressedAt: _talk.lock.pressedAt)) {
      _talk.tell(t.refused.notTaken);
      return false;
    }
    final reply = client.state.answers[_id]?.reply;
    _talk.memory.given[_id] = (
      question: question,
      words: reply == null ? null : replyText(reply),
      at: Timestamp(deviceNow().toUtc().toIso8601String()),
    );
    return true;
  }

  String? _answerFromField(String text) {
    if (isChanging(_talk.state)) return t.update.cannotSend;
    if (!_seen.isWhole) return _waiting(_talk.state);
    if (codePoints(text) > noteMax) return t.conversation.tooLongAnswer('4.000');
    return _send(OwnReplies([QuestionReply(chosen: const [], ownWords: text)])) ? null : t.conversation.answerAgain;
  }

  void _choose(ApprovalKnown? approval, RefusalKnown? refusal) {
    if (approval == ApprovalKnown.reply) {
      _fill(_filled.copyWith(tried: true));
      final missing = unanswered(_questions, _filled.questions).firstOrNull;
      if (missing == null) {
        _send(OwnReplies(repliesOf(_questions, _filled.questions)));
      } else {
        _goTo(_firstOf(missing));
      }
      return;
    }
    final PlainChoice? choice = switch ((approval, refusal)) {
      (ApprovalKnown.approveOnce, _) => .approveOnce,
      (ApprovalKnown.approveForSession, _) => .approveForSession,
      (_, RefusalKnown.deny) => .deny,
      (_, RefusalKnown.cancelTask) => .cancelTask,
      (_, RefusalKnown.dismiss) => .dismiss,
      _ => null,
    };
    if (choice != null) _send(choice);
  }

  FocusNode _firstOf(int question) => _firsts[question] ??= FocusNode(debugLabel: 'a question');

  void _goTo(FocusNode node) {
    node.requestFocus();
    final at = node.context?.findRenderObject();
    if (at != null && _scroll.hasClients) _scroll.position.ensureVisible(at, alignment: 0.5);
  }

  void _fillQuestion(int at, FilledQuestion question) => _fill(
    _filled.copyWith(
      questions: [
        for (final i in Iterable<int>.generate(_questions.length)) i == at ? question : filledAt(_filled.questions, i),
      ],
    ),
  );

  @override
  Widget build(BuildContext context) => Select<_Read>(
    (state) => (
      fresh: state.details[_id],
      request: readOf(state, _id),
      refusal: state.requestRefusals[_id],
      isLive: state.status == ConnectionStatus.live,
      isChanging: isChanging(state),
    ),
    same: (a, b) =>
        identical(a.fresh, b.fresh) &&
        identical(a.request, b.request) &&
        a.refusal == b.refusal &&
        a.isLive == b.isLive &&
        a.isChanging == b.isChanging,
    builder: (context, read, _) {
      final request = read.request;
      if (!identical(request, _request)) {
        _request = request;
        _about = '${_id.value} ${request == null ? '' : jsonEncode(request.toJson())}';
      }
      _seen.watch(read.fresh);
      final log = LogHeight.of(context);
      // Little height, as at 200% zoom or on a phone on its side: the letter scrolls with the conversation.
      final room = log < 360 ? double.infinity : log - 36;
      return ConstrainedBox(
        constraints: BoxConstraints(maxHeight: room),
        child: SingleChildScrollView(
          child: Padding(
            padding: const EdgeInsets.only(top: 16, bottom: 18),
            child: request == null
                ? _unread(read)
                : ListenableBuilder(
                    listenable: _seen,
                    builder: (context, _) => _whole(context, read, request, room - 16 - 18),
                  ),
          ),
        ),
      );
    },
  );

  Widget _unread(_Read read) => Padding(
    padding: _side,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        widget.head,
        const SizedBox(height: 13),
        _Title(questionOf(widget.request)),
        const SizedBox(height: 12),
        if (read.refusal case final refusal?) ...[
          _Status(t.request.notRead(whyNot(refusal)), isTrouble: true),
          const SizedBox(height: 16),
          LogAnswers(
            log: _talk.log,
            requestId: _id,
            child: SelectionContainer.disabled(
              child: Answers(
                children: [
                  LetterAnswer(
                    lock: _talk.lock,
                    onPress: () => _talk.client.readRequest(_id),
                    child: Text(t.request.retry),
                  ),
                ],
              ),
            ),
          ),
        ] else
          _Status(t.request.loading),
      ],
    ),
  );

  Widget _whole(BuildContext context, _Read read, BotRequest request, double room) {
    final _Ask(:talk, :bot, :answer, :head) = widget;
    final only = onlyQuestion(request);
    final isOpen = takesAnswer(answer);
    final approves = offeredAnswers(request).approvals.isNotEmpty;
    final waits = _seen.isWhole ? null : _waiting(talk.state);
    final said = [
      Padding(padding: _side, child: head),
      // Over the request and not under it: a letter is held by its foot, and this comes and goes with the connection.
      if (isOpen && approves && waits != null)
        Padding(
          padding: const EdgeInsets.fromLTRB(18, 12, 18, 0),
          child: Text(waits, style: TextStyles.note.copyWith(color: context.talk.support)),
        ),
    ];
    final line = MediaQuery.textScalerOf(context).scale(TextStyles.body.fontSize!) * TextStyles.body.height!;
    return Yielding(
      max: room,
      least: 4 * line,
      gives: said.length,
      children: [
        ...said,
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10),
          child: KeyScroll(
            scroll: _scroll,
            label: t.request.detail(spokenName(bot)),
            child: SingleChildScrollView(
              controller: _scroll,
              padding: const EdgeInsets.fromLTRB(8, 13, 8, 0),
              child: Column(
                key: _seen.region,
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: 10,
                children: _detail(context, request, only, isOpen ? waits : null, isOpen: isOpen),
              ),
            ),
          ),
        ),
        if (answer?.status case Failed(:final reason))
          Padding(
            padding: const EdgeInsets.fromLTRB(18, 12, 18, 0),
            child: _Status(t.request.notAnswered(whyNot(reason)), isTrouble: true),
          ),
        if (isOpen)
          Padding(
            padding: const EdgeInsets.fromLTRB(18, 16, 18, 0),
            child: LogAnswers(
              log: talk.log,
              requestId: _id,
              child: SelectionContainer.disabled(child: _answers(request, only, waits)),
            ),
          ),
      ],
    );
  }

  List<Widget> _detail(
    BuildContext context,
    BotRequest request,
    Question? only,
    String? waits, {
    required bool isOpen,
  }) {
    final bot = widget.bot;
    final small = TextStyles.note.copyWith(color: context.talk.support);
    final machine = t.request.machine(isolate(displayName(request.machine)));
    final recommended = request.recommended;
    String? recommendedIn(int question) =>
        recommended != null && recommended.question == question ? recommended.option : null;
    if (only != null) {
      final reason = request.reason;
      return [
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 4,
          children: [
            DefaultTextStyle.merge(
              style: small,
              child: Dotted([if (!isBlank(only.header)) Said(inFull(only.header)), Said(machine)]),
            ),
            _Title(inFull(only.prompt)),
          ],
        ),
        if (reason != null) Said(inFull(reason.value), style: TextStyles.body),
        if (isOpen && only.options.isNotEmpty)
          Padding(
            padding: const EdgeInsets.only(top: 6),
            child: SelectionContainer.disabled(
              child: DirectAnswers(
                question: only,
                recommended: recommendedIn(0),
                lock: _talk.lock,
                waits: waits,
                onPick: (label) => _send(
                  OwnReplies([
                    QuestionReply(chosen: [label]),
                  ]),
                ),
              ),
            ),
          ),
      ];
    }
    final questions = _questions;
    final missing = _filled.tried ? unanswered(questions, _filled.questions) : const <int>[];
    return [
      _Title(questionOf(widget.request)),
      if (widget.request.kind != RequestKindKnown.questions)
        Text.rich(
          TextSpan(
            text: '${t.request.says(isolate(bot.name))} ',
            style: small,
            children: [
              TextSpan(
                text: isolate(inFull(widget.request.summary.value)),
                style: TextStyles.body.copyWith(color: context.fold.color.text),
              ),
            ],
          ),
        ),
      RequestDetailView(
        request: request,
        botName: bot.name,
        questions: [
          for (final (at, question) in questions.indexed)
            QuestionFields(
              question: question,
              recommended: recommendedIn(at),
              filled: filledAt(_filled.questions, at),
              isMissing: missing.contains(at),
              lock: _talk.lock,
              onChanged: (filled) => _fillQuestion(at, filled),
              first: _firstOf(at),
            ),
        ],
      ),
      Text(machine, style: small),
    ];
  }

  Widget _answers(BotRequest request, Question? only, String? waits) => _filled.noting
      ? NoteField(
          key: const ValueKey('note'),
          about: _about,
          botName: widget.bot.name,
          lock: _talk.lock,
          note: _filled.note,
          onNote: (note) => _fill(_filled.copyWith(note: note)),
          onSend: (note) => _send(OwnNote(note)),
          onBack: () {
            _fill(_filled.copyWith(noting: false));
            WidgetsBinding.instance.addPostFrameCallback((_) {
              if (mounted) _noteButton.requestFocus();
            });
          },
        )
      : RequestAnswers(
          key: const ValueKey('answers'),
          request: request,
          about: _about,
          lock: _talk.lock,
          waits: waits,
          isDirect: only != null,
          onWords: only?.ownWords == true ? () => _talk.answerInWords(answerTo(widget.bot, only!, _id)) : null,
          onChoose: _choose,
          onNote: () => _fill(_filled.copyWith(noting: true)),
          noteButton: _noteButton,
        );
}

class _Status extends StatelessWidget {
  const _Status(this.text, {this.isTrouble = false});
  final String text;
  final bool isTrouble;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    liveRegion: true,
    child: Text(
      text,
      style: TextStyles.hint.copyWith(color: isTrouble ? context.fold.color.stoppedTalk : context.talk.support),
    ),
  );
}

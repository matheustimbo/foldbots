import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../platform/device.dart';
import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/channels.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/act_face.dart';
import '../../ui/aloud.dart';
import '../../ui/answer.dart';
import '../../ui/asking.dart';
import '../../ui/avatar.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/page_frame.dart';
import '../../ui/part_name.dart';
import '../../ui/peek.dart';
import '../../ui/press.dart';
import '../../ui/said.dart';
import '../../ui/still.dart';
import '../../ui/toast.dart';
import '../../words/native_pt_br.dart';
import '../../words/tasks_pt_br.dart';
import '../../words/time.dart';
import '../../words/words.dart';

/// The page of updates: which version runs, whether there is a newer one, and how far the owner's update is:
/// `Update.tsx`. What it says comes from [updatePage]. It never says that something went by itself: each step is what
/// the service said last.
class UpdateScreen extends StatefulWidget {
  const UpdateScreen({super.key});

  @override
  State<UpdateScreen> createState() => _UpdateScreenState();
}

typedef _Told = ({HeldUpdate update, bool isLive, ClientId? me});

class _UpdateScreenState extends State<UpdateScreen> {
  final _scrolls = FocusNode(debugLabel: 'the page of updates', skipTraversal: true);
  late final FoldClient _client = ClientScope.of(context).client;
  Cancel? _release;

  /// The end of an update that the owner read and goes on from.
  UpdateRunId? _passed;

  /// The offer on screen, and what the card says, as of the last build.
  UpdateOfferId? _offer;
  Object? _step;

  @override
  void initState() {
    super.initState();
    // The client tells whoever listens at once, which the first build does not take.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _release = _client.showUpdate();
    });
  }

  @override
  void dispose() {
    final release = _release;
    // The pages are not built again while this one goes.
    if (release != null) WidgetsBinding.instance.addPostFrameCallback((_) => release());
    _scrolls.dispose();
    super.dispose();
  }

  void _shows(UpdatePage page, {required bool canPress}) {
    // Another version came out while the owner read about this one.
    final offer = page is OfferPage ? page.offer.offerId : null;
    final isNewer = _offer != null && offer != null && _offer != offer;
    _offer = offer;
    // What has the focus may go with the card before. The page keeps it, or the keyboard would begin again from its top.
    final step = (page.runtimeType, page is PlainUpdatePage ? page : null, canPress);
    final isOther = _step != null && _step != step;
    _step = step;
    final focus = FocusManager.instance.primaryFocus;
    final had = isOther && focus?.context?.findAncestorWidgetOfExactType<_Card>() != null ? focus : null;
    if (!isNewer && had == null) return;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (isNewer) Toaster.of(context).say(t.update.offer.newer);
      if (had != null && (had.context == null || !had.hasFocus)) _scrolls.requestFocus();
    });
  }

  void _look() {
    if (!_client.lookForUpdate()) Toaster.of(context).say(t.update.tooSoon);
  }

  void _goOn() {
    final now = _client.state.update.now;
    now?.offer == null ? _look() : setState(() => _passed = now?.last?.run.runId);
  }

  @override
  Widget build(BuildContext context) => Now(
    (context, now) => Select(
      (state) => (update: state.update, isLive: state.status == ConnectionStatus.live, me: state.clientId),
      builder: (context, told, _) => _page(context, told, now),
    ),
  );

  Widget _page(BuildContext context, _Told told, DateTime now) {
    final update = told.update.now;
    final last = update?.last?.run.runId;
    final page = updatePage(told.update, goesOn: last != null && last == _passed);
    if (update == null || page == null) return const SizedBox.shrink();
    final Update(:running, :offer) = update;
    final card = _Card(
      page: page,
      told: told,
      now: now,
      running: versionDate(running.madeAt, now, offer?.madeAt),
      offered: offer == null ? null : versionDate(offer.madeAt, now, running.madeAt),
      onLook: _look,
      onGoOn: _goOn,
    );
    _shows(page, canPress: told.isLive && !card.isStarting);
    // A page comes with the service, so there the one card is about both.
    final openStore = kIsWeb ? null : ThisDevice.of(context).openStore;
    final version = t.update.version(card.running);
    return PageFrame(
      title: t.update.title,
      under: openStore == null ? version : null,
      back: t.devices.back,
      onBack: context.shellWidth.beside ? null : RouterScope.of(context).up,
      scrollFocus: _scrolls,
      child: Stack(
        children: [
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (openStore != null)
                PartName(
                  nativeWords.updateServer,
                  // With large letters it goes on under itself.
                  aside: Expanded(
                    child: Text(
                      version,
                      style: TextStyles.hint.copyWith(color: context.talk.support),
                      textAlign: TextAlign.end,
                    ),
                  ),
                ),
              KeyedSubtree(key: const ValueKey('the card'), child: card),
              if (openStore != null) ...[
                const SizedBox(height: 26),
                PartName(nativeWords.updateApp),
                _AppCard(openStore),
              ],
            ],
          ),
          Positioned(left: 0, top: 0, child: Aloud(card.says)),
        ],
      ),
    );
  }
}

class _Card extends StatelessWidget {
  const _Card({
    required this.page,
    required this.told,
    required this.now,
    required this.running,
    required this.offered,
    required this.onLook,
    required this.onGoOn,
  });

  final UpdatePage page;
  final _Told told;
  final DateTime now;

  /// The dates of the version that runs and of the one offered, told apart when they are of the same day.
  final String running;
  final String? offered;
  final VoidCallback onLook;
  final VoidCallback onGoOn;

  UpdateAsked? get _start => told.update.asked?.command is StartUpdate ? told.update.asked : null;

  /// The owner said yes, and the service has not begun yet.
  bool get isStarting => _start != null && _start!.status is! Failed;

  /// The title of the card.
  String get says {
    final words = t.update;
    return switch (page) {
      PlainUpdatePage.looking => words.looking.says,
      PlainUpdatePage.current => words.current.says,
      PlainUpdatePage.neverLooked => words.neverLooked.says,
      PlainUpdatePage.leaving => words.leaving.says,
      PlainUpdatePage.underWay => words.going.other,
      PlainUpdatePage.done => words.done.says(running),
      PlainUpdatePage.wentBack => words.wentBack.says(running),
      PlainUpdatePage.ended => words.ended.says,
      PlainUpdatePage.historyChanged => words.history.says,
      PlainUpdatePage.failedThreeTimes => words.threeTimes.says,
      LookFailedPage() => words.noAnswer.says,
      OfferPage() => words.offer.says(offered ?? ''),
      LeftPage() => words.left.says,
      PreparingPage(:final step) => step == 1 ? words.going.fetching : words.going.building,
      ChangingPage(:final isLate) => isLate ? words.late.says : words.going.changing,
      FailedPage() => words.failed.says,
      NeedsComputerPage() => words.computer.says,
    };
  }

  /// Who did it, as the end of a sentence. Of this device nothing is said.
  String _whom(UpdateDevice? by) => switch (whoOf(by, told.me)) {
    Someone.here => '',
    Someone.computer => t.update.whom.computer,
    OtherDevice(:final name) => t.update.whom.device(
      isolate(switch (displayName(name)) {
        '' => t.devices.unnamed,
        final name => name,
      }),
    ),
  };

  /// When the update began, and who began it when it was not this device.
  Widget? get _began => switch (told.update.now?.run) {
    null => null,
    final run => _Aside(t.update.going.began(beganAt(run.at, now), _whom(run.by))),
  };

  /// When it was left and by whom. Whoever left it here knows.
  Widget? _whoLeft(LeftUpdate left) => switch (_whom(left.by)) {
    '' => null,
    final by => _Aside(t.update.left.at(beganAt(left.at, now), by)),
  };

  Widget _again(String says, {bool brief = false, bool strong = false}) =>
      _Act(says, isReady: told.isLive, brief: brief, strong: strong, onPress: onLook);

  @override
  Widget build(BuildContext context) {
    final words = t.update;
    final isLive = told.isLive;
    switch (page) {
      case PlainUpdatePage.looking:
        return PaperCard(head: words.looking.head, says: says, brief: true);
      case PlainUpdatePage.current:
        return PaperCard(
          icon: Pic.check,
          head: words.current.head,
          says: says,
          brief: true,
          children: [_First(words.current.hint(running)), _again(words.lookAgain, brief: true)],
        );
      case PlainUpdatePage.neverLooked:
        return PaperCard(
          icon: Pic.update,
          head: words.neverLooked.head,
          says: says,
          brief: true,
          children: [_First(words.neverLooked.hint), _again(words.look, brief: true)],
        );
      case LookFailedPage(:final isComputer):
        return PaperCard(
          icon: Pic.network,
          head: words.noAnswer.head,
          says: says,
          children: [
            _First(isComputer ? words.noAnswer.computer : words.noAnswer.hint),
            _again(words.tryAgain, strong: true),
          ],
        );
      case final OfferPage page:
        return _OfferCard(page, says: says, isLive: isLive, asked: _start);
      case PreparingPage(:final step):
        return PaperCard(
          head: words.going.head,
          aside: Text(words.going.step(step)),
          says: says,
          children: [
            _First(words.going.stillWorks),
            ?_began,
            _Steps(step),
            if (told.update.now?.run?.runId case final runId?) _Leave(runId, isReady: isLive),
          ],
        );
      case PlainUpdatePage.leaving:
        return PaperCard(head: words.leaving.head, says: says, brief: true, children: [_First(words.leaving.hint)]);
      case LeftPage(:final left):
        return PaperCard(
          icon: Pic.check,
          head: words.left.head,
          says: says,
          children: [
            _First(words.left.hint(running)),
            ?_whoLeft(left),
            if (offered == null)
              _again(words.lookAgain)
            else
              _Act(words.left.see, onPress: ClientScope.of(context).client.passLeft),
          ],
        );
      case ChangingPage(isLate: true):
        return PaperCard(
          icon: Pic.clock,
          head: words.going.head,
          aside: Text(words.going.step(3)),
          says: says,
          children: [_First(words.late.hint), _Command(words.status), _Aside(words.late.then)],
        );
      case ChangingPage():
        return PaperCard(
          head: words.going.head,
          aside: Text(words.going.step(3)),
          says: says,
          children: [_First(words.going.comesBack), ?_began, const _Steps(3)],
        );
      case PlainUpdatePage.underWay:
        return PaperCard(head: words.going.head, says: says, children: [?_began]);
      case PlainUpdatePage.done:
        return PaperCard(
          icon: Pic.check,
          head: words.done.head,
          aside: Text(t.time.now),
          says: says,
          children: [_First(words.done.hint)],
        );
      case FailedPage(:final problem):
        final unknown = words.failed.unknown;
        final why = problem is UpdateProblemKnown ? words.failed.why(problem) : null;
        return PaperCard(
          icon: Pic.stop,
          head: words.failed.head,
          says: says,
          children: [
            _First(words.failed.stays(running)),
            _Way(why?.says ?? unknown.says, then: why?.then ?? unknown.then),
            _Act(words.tryAgain, onPress: onGoOn),
          ],
        );
      case PlainUpdatePage.historyChanged:
        return PaperCard(
          icon: Pic.stop,
          head: words.failed.head,
          says: says,
          wrong: true,
          children: [
            _First(words.history.hint),
            _Text(words.failed.stays(running)),
            _Way(words.history.first, then: words.history.run, command: words.status),
          ],
        );
      case PlainUpdatePage.failedThreeTimes:
        return PaperCard(
          icon: Pic.computer,
          head: words.computer.head,
          says: says,
          children: [_First(words.threeTimes.hint(running)), _Command(words.bring), _Aside(words.threeTimes.then)],
        );
      case PlainUpdatePage.wentBack:
        return PaperCard(
          icon: Pic.update,
          head: words.failed.head,
          says: says,
          children: [_First(words.wentBack.hint), _again(words.lookAgain)],
        );
      case PlainUpdatePage.ended:
        return PaperCard(
          icon: Pic.update,
          head: words.ended.head,
          says: says,
          children: [_First(words.ended.hint(running)), _again(words.lookAgain)],
        );
      case NeedsComputerPage(:final offer):
        return PaperCard(
          icon: Pic.computer,
          head: words.computer.head,
          says: says,
          children: [_First(words.computer.hint(offer == null ? null : offered)), _Command(words.bring)],
        );
    }
  }
}

/// The app itself, which the service does not bring. Nobody here knows whether there is a newer one.
class _AppCard extends StatelessWidget {
  const _AppCard(this.openStore);
  final Future<bool> Function() openStore;

  @override
  Widget build(BuildContext context) => PaperCard(
    icon: Pic.phone,
    head: nativeWords.store,
    says: nativeWords.appComes,
    brief: true,
    children: [
      _First(nativeWords.appHint),
      _Act(
        nativeWords.openStore,
        brief: true,
        onPress: () async {
          final toaster = Toaster.of(context);
          if (!await openStore()) toaster.say(nativeWords.storeShut);
        },
      ),
    ],
  );
}

/// A paragraph of a card.
class _Text extends StatelessWidget {
  const _Text(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 6),
    child: Text(text, style: TextStyles.body),
  );
}

/// The one under the title.
class _First extends StatelessWidget {
  const _First(this.text);
  final String text;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 9),
    child: Text(text, style: TextStyles.body),
  );
}

/// One that says less.
class _Aside extends StatelessWidget {
  const _Aside(this.text, {this.over = 6});
  final String text;
  final double over;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.only(top: over),
    child: Text(text, style: TextStyles.hint.copyWith(color: context.talk.support)),
  );
}

/// What to run at the computer.
class _Command extends StatelessWidget {
  const _Command(this.line);
  final String line;

  @override
  Widget build(BuildContext context) => CopyBox(code: true, over: 13, text: line, copied: t.update.commandCopied);
}

/// The next step, on a ground of its own.
class _Way extends StatelessWidget {
  const _Way(this.says, {required this.then, this.command});
  final String says;
  final String then;
  final String? command;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    return Padding(
      padding: const EdgeInsets.only(top: 15),
      child: DecoratedBox(
        decoration: BoxDecoration(color: talk.background, borderRadius: ActFace.radius),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 14, 13),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Text(says, style: TextStyles.strong),
              Padding(
                padding: const EdgeInsets.only(top: 3),
                child: Text(then, style: TextStyles.hint.copyWith(color: talk.support)),
              ),
              if (command case final command?)
                CopyBox(code: true, bare: true, over: 2, text: command, copied: t.update.commandCopied),
            ],
          ),
        ),
      ),
    );
  }
}

/// One press that loses nothing. [isReady]: there is a connection to ask by.
class _Act extends StatelessWidget {
  const _Act(this.says, {required this.onPress, this.isReady = true, this.brief = false, this.strong = false});
  final String says;
  final VoidCallback onPress;
  final bool isReady;
  final bool brief;
  final bool strong;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.only(top: brief ? 14 : 16),
    child: Answers(
      children: [AnswerButton(says, strong: strong, disabled: !isReady, onPress: onPress)],
    ),
  );
}

/// One press leaves the update: nothing is lost. The button comes near where the finger said yes, so an early press on it
/// does nothing.
class _Leave extends StatelessWidget {
  const _Leave(this.runId, {required this.isReady});
  final UpdateRunId runId;
  final bool isReady;

  @override
  Widget build(BuildContext context) {
    final face = AnswerFace(
      disabled: !isReady,
      child: Text(
        t.update.going.leave,
        style: AnswerFace.text.copyWith(color: isReady ? context.talk.answerText : null),
        textAlign: TextAlign.center,
      ),
    );
    return Padding(
      padding: const EdgeInsets.only(top: 16),
      child: isReady
          ? StillPress(
              about: runId.value,
              least: Asking.armed,
              radius: AnswerFace.radius,
              onPress: () => ClientScope.of(context).client.leaveUpdate(runId),
              child: face,
            )
          : DisabledAnswer(child: face),
    );
  }
}

/// What is done, what goes on and what comes. No bar and no percentage: nobody knows one.
class _Steps extends StatelessWidget {
  const _Steps(this.now);

  /// 1 to 3.
  final int now;

  @override
  Widget build(BuildContext context) {
    final steps = t.update.steps;
    final all = [
      (steps.fetch.says, steps.fetch.hint),
      (steps.build.says, steps.build.hint),
      (steps.change.says, steps.change.hint),
    ];
    return Padding(
      padding: const EdgeInsets.only(top: 14),
      child: CustomPaint(
        painter: _DashedOver(context.talk.border),
        child: Padding(
          padding: const EdgeInsets.only(top: 14),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (i, (says, hint)) in all.indexed)
                _Step(says, hint: hint, at: (i + 1).compareTo(now), isLast: i == all.length - 1),
            ],
          ),
        ),
      ),
    );
  }
}

/// The dashed line under the head of a card, at the top of what is under it.
class _DashedOver extends DashedUnder {
  const _DashedOver(super.color);

  @override
  void paint(Canvas canvas, Size size) => super.paint(canvas, Size(size.width, 1));
}

class _Step extends StatelessWidget {
  const _Step(this.says, {required this.hint, required this.at, required this.isLast});
  final String says;
  final String? hint;

  /// Before 0 it is done, at 0 it goes on, and after that it comes.
  final int at;
  final bool isLast;

  static const _mark = 26.0;

  /// Between two steps, under what ends the first.
  static const _apart = 5.0;

  @override
  Widget build(BuildContext context) {
    final steps = t.update.steps;
    final talk = context.talk;
    final (isDone, isNow) = (at < 0, at == 0);
    final line = context.fold.color.line;
    final step = MergeSemantics(
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: 11,
        children: [
          DecoratedBox(
            decoration: BoxDecoration(
              shape: BoxShape.circle,
              color: isDone
                  ? talk.answer
                  : isNow
                  ? talk.strong
                  : null,
              border: isDone || isNow ? null : Border.all(color: line, width: 1.5),
            ),
            child: SizedBox.square(
              dimension: _mark,
              child: Center(
                child: isDone
                    ? PicIcon(Pic.check, size: 15, stroke: 2.8, color: talk.answerText)
                    : isNow
                    ? Dots.sign(size: 4, gap: 2.5, color: talk.strongText)
                    : null,
              ),
            ),
          ),
          Expanded(
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  says,
                  semanticsLabel:
                      '$says${isDone
                          ? steps.done
                          : isNow
                          ? steps.now
                          : steps.later}',
                  style: isNow
                      ? TextStyles.strong.copyWith(height: _mark / 16)
                      : TextStyles.body.copyWith(height: _mark / 16, color: talk.support),
                ),
                if (hint != null && !isDone) Text(hint!, style: TextStyles.hint.copyWith(color: talk.support)),
              ],
            ),
          ),
        ],
      ),
    );
    if (isLast) return step;
    return CustomPaint(
      painter: _StepLine(line),
      child: Padding(
        padding: const EdgeInsets.only(bottom: 14 + _apart),
        child: step,
      ),
    );
  }
}

/// From the mark of a step to that of the next.
class _StepLine extends CustomPainter {
  const _StepLine(this.color);
  final Color color;

  @override
  void paint(Canvas canvas, Size size) => canvas.drawRect(
    Rect.fromLTRB(12.25, _Step._mark + 2, 13.75, size.height - 2 - _Step._apart),
    Paint()..color = color,
  );

  @override
  bool shouldRepaint(_StepLine old) => old.color != color;
}

/// The version that can be brought: what changes, who would stop, and the button that asks before it begins.
class _OfferCard extends StatefulWidget {
  const _OfferCard(this.page, {required this.says, required this.isLive, required this.asked});
  final OfferPage page;
  final String says;
  final bool isLive;

  /// The start that the owner asked for.
  final UpdateAsked? asked;

  @override
  State<_OfferCard> createState() => _OfferCardState();
}

class _OfferCardState extends State<_OfferCard> {
  final _asking = Asking.standing();
  final _acts = GlobalKey();

  @override
  void dispose() {
    _asking.dispose();
    super.dispose();
  }

  void _asked() {
    ClientScope.of(context).client.forgetUpdateAsked();
    // What takes the question back comes under it, and may be past the foot of the page. This comes before the button's
    // own look at where it is, so that is the place the owner sees it in.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_acts.currentContext case final acts?) reveal(acts);
    });
  }

  /// What the state does not explain by itself.
  String? get _refusal => switch (widget.asked?.status) {
    Failed(reason: Rejected(rejection: CommandRejectionKnown.computerUnreachable)) => t.update.offer.silent,
    Failed(
      reason: Rejected(
        rejection: CommandRejectionKnown.offerGone ||
            CommandRejectionKnown.updateOpen ||
            CommandRejectionKnown.needsComputer,
      ),
    ) =>
      null,
    Failed() => t.update.offer.refused,
    _ => null,
  };

  @override
  Widget build(BuildContext context) {
    final words = t.update.offer;
    final UpdateOffer(:offerId, :changes, :moreChanges) = widget.page.offer;
    final isStarting = widget.asked != null && widget.asked!.status is! Failed;
    final isReady = widget.isLive && !isStarting;
    _asking.about(isReady ? offerId.value : null);
    return PaperCard(
      icon: Pic.update,
      head: words.head,
      says: widget.says,
      children: [
        if (changes.isEmpty && moreChanges == 0)
          _First(words.internal)
        else ...[
          Padding(
            padding: const EdgeInsets.only(top: 13, bottom: 3),
            child: Semantics(
              header: true,
              child: Text(words.changes, style: TextStyles.hintStrong.copyWith(color: context.talk.support)),
            ),
          ),
          for (final (i, change) in changes.indexed) _Change(isFirst: i == 0, child: Said(inFull(change))),
          if (moreChanges > 0) _Change(isFirst: changes.isEmpty, child: Text(words.more(moreChanges))),
        ],
        const _AtWork(),
        const _TasksStop(),
        _Aside(words.then, over: 13),
        if (widget.page.lookFailed) _Aside(words.old),
        if (_refusal case final refusal?) Padding(padding: const EdgeInsets.only(top: 9), child: Trouble(refusal)),
        const SizedBox(height: 15),
        ListenableBuilder(
          key: _acts,
          listenable: _asking,
          builder: (context, _) => _buttons(context, offerId, isStarting: isStarting, isReady: isReady),
        ),
      ],
    );
  }

  Widget _buttons(BuildContext context, UpdateOfferId offerId, {required bool isStarting, required bool isReady}) {
    final words = t.update.offer;
    final talk = context.talk;
    final stopped = context.fold.color.stoppedTalk;
    final asks = _asking.isAsking;
    final text = Text(
      asks || isStarting ? words.confirm : words.start,
      style: TextStyles.strong.copyWith(
        color: asks
            ? stopped
            : isReady
            ? talk.answerText
            : null,
      ),
      textAlign: TextAlign.center,
    );
    return Stack(
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 4,
          children: [
            if (isReady)
              AskPress(
                asking: _asking,
                onAsk: _asked,
                onConfirm: () => ClientScope.of(context).client.startUpdate(offerId),
                radius: ActFace.radius,
                child: ActFace(height: 50, color: asks ? null : talk.answer, ring: asks ? stopped : null, child: text),
              )
            else
              DisabledAnswer(
                child: ActFace(height: 50, ring: talk.border, ringWidth: Sizes.border, child: text),
              ),
            if (asks)
              Press(
                onPress: _asking.cancel,
                radius: ActFace.radius,
                child: ActFace(
                  height: 46,
                  child: Text(words.cancel, style: TextStyles.strong, textAlign: TextAlign.center),
                ),
              ),
          ],
        ),
        Aloud(asks ? t.devices.again : (_asking.wasWithdrawn ? t.confirm.withdrawn : null)),
      ],
    );
  }
}

/// One change of the version, beside a small folded sheet.
class _Change extends StatelessWidget {
  const _Change({required this.isFirst, required this.child});
  final bool isFirst;
  final Widget child;

  @override
  Widget build(BuildContext context) => Padding(
    padding: EdgeInsets.only(top: isFirst ? 0 : 6),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.fromLTRB(2, 8.5, 8, 0),
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: context.fold.color.line,
              borderRadius: const BorderRadius.all(Radius.circular(1.5)).copyWith(topRight: const Radius.circular(3)),
            ),
            child: const SizedBox.square(dimension: 6),
          ),
        ),
        Expanded(
          child: DefaultTextStyle.merge(style: TextStyles.body, child: child),
        ),
      ],
    ),
  );
}

/// Who works now, and the rule for whoever works then. The number is of now, and no promise.
class _AtWork extends StatelessWidget {
  const _AtWork();

  /// The faces of the bots at work: as many as fit beside what is said of them.
  static const _faces = 3;
  static const _size = 36.0;
  static const _step = _size - 9;

  /// Less, and the faces go over what is said of them: a window of 360.
  static const _littleRoom = 264.0;

  @override
  Widget build(BuildContext context) => Select(
    // Of a bot that the update cuts in a task the page says that it goes on: that is another box.
    (state) {
      final cut = {for (final task in _TasksStopState.cut(state)) task.botId};
      return (
        bots: cut.isEmpty
            ? state.bots
            : [
                for (final bot in state.bots)
                  if (!cut.contains(bot.botId)) bot,
              ],
        hasTasks: cut.isNotEmpty,
      );
    },
    same: (a, b) => a.hasTasks == b.hasTasks && listEquals(a.bots, b.bots),
    builder: (context, view, _) {
      final (:bots, :hasTasks) = view;
      final words = t.update.offer;
      final talk = context.talk;
      final (:working, :waiting) = botsAtWork(bots);
      final all = [...working, ...waiting];
      if (all.isEmpty && hasTasks) return const SizedBox(height: 6);
      final says = Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(switch ((working.length, waiting.length)) {
            (0, 0) => words.nobody,
            (final n, 0) => words.working(n),
            (0, final n) => words.waiting(n),
            (final n, final w) => words.both(n, w),
          }, style: TextStyles.strong),
          if (all.isNotEmpty)
            Text(
              namesOf([for (final bot in all) isolate(bot.name)]),
              style: TextStyles.hint.copyWith(color: talk.support),
            ),
        ],
      );
      final shown = all.take(_faces).toList();
      final faces = shown.isEmpty
          ? null
          : SizedBox(
              width: _size + _step * (shown.length - 1),
              height: _size,
              child: Stack(
                children: [
                  for (final (i, bot) in shown.indexed)
                    Positioned(
                      key: ValueKey(bot.botId),
                      left: _step * i,
                      child: Avatar(bot, size: _size),
                    ),
                ],
              ),
            );
      return Padding(
        padding: const EdgeInsets.only(top: 15),
        child: DecoratedBox(
          decoration: BoxDecoration(color: talk.background, borderRadius: ActFace.radius),
          child: Padding(
            padding: const EdgeInsets.fromLTRB(14, 11, 14, 12),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (faces == null)
                  says
                else
                  LayoutBuilder(
                    builder: (context, room) => room.maxWidth < _littleRoom
                        ? Column(crossAxisAlignment: CrossAxisAlignment.start, spacing: 6, children: [faces, says])
                        : Row(
                            spacing: 11,
                            children: [
                              faces,
                              Expanded(child: says),
                            ],
                          ),
                  ),
                Padding(
                  padding: EdgeInsets.only(top: faces == null ? 3 : 8),
                  child: Text(waiting.isEmpty ? words.stops : words.stopsWaiting, style: TextStyles.hint),
                ),
              ],
            ),
          ),
        ),
      );
    },
  );
}

/// The tasks that the update would cut, which go on by themselves after it.
class _TasksStop extends StatefulWidget {
  const _TasksStop();

  @override
  State<_TasksStop> createState() => _TasksStopState();
}

class _TasksStopState extends State<_TasksStop> {
  Cancel? _release;

  @override
  void initState() {
    super.initState();
    onceHere(() => _release = ClientScope.of(context).client.showOpenTasks());
  }

  @override
  void dispose() {
    _release?.call();
    super.dispose();
  }

  /// Those that a bot is at. One that waits already goes on waiting.
  static Iterable<Task> cut(ClientState state) =>
      !hasTasks(state) ? const [] : state.tasks.openList.tasks.where((task) => task.state is TaskStateRunning);

  @override
  Widget build(BuildContext context) => Select(
    (state) => cut(state).length,
    builder: (context, n, _) => n == 0
        ? const SizedBox.shrink()
        : Padding(
            padding: const EdgeInsets.only(top: 9),
            child: DecoratedBox(
              decoration: BoxDecoration(color: context.talk.background, borderRadius: ActFace.radius),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(14, 11, 14, 2),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(taskWords.stop(n), style: TextStyles.strong),
                    const SizedBox(height: 3),
                    Text(taskWords.goOnAfter(n), style: TextStyles.hint),
                    Press(
                      onPress: () => RouterScope.of(context).go(const TasksRoute(), beside: context.shellWidth.beside),
                      radius: const BorderRadius.all(Radius.circular(8)),
                      focusOutside: true,
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(minHeight: Sizes.touch),
                        child: Align(
                          alignment: AlignmentDirectional.centerStart,
                          widthFactor: 1,
                          heightFactor: 1,
                          child: Text(
                            taskWords.seeAll,
                            style: TextStyles.choice.copyWith(color: context.fold.color.brand),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
  );
}

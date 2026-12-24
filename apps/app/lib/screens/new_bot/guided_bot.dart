import 'dart:math';

import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState;

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/card.dart';
import '../../ui/folded.dart';
import '../../ui/icon.dart';
import '../../ui/line_field.dart';
import '../../ui/page_buttons.dart';
import '../../ui/picks.dart';
import '../../ui/press.dart';
import '../../ui/rows.dart';
import '../../ui/said.dart';
import '../../ui/shared_width.dart';
import '../../words/words.dart';
import '../bot_face/face_parts.dart';
import '../bot_folder/folder_trail.dart';
import '../edit_bot/bot_pages.dart';
import 'bot_fields.dart';
import 'controls.dart';
import 'make_frame.dart';
import 'making_words.dart';
import 'quick_bot.dart';
import 'work.dart';

typedef _Shows = ({
  BotDraft draft,
  bool isSending,
  Stopped? stopped,

  /// What is said under the open question.
  String? wrong,
  FolderPath fresh,
  bool existing,
  bool edits,
  WorkOffers can,
});

/// The first bot of all: one question at a time, with an answer ready in each, and what was answered still in sight.
class GuidedBot extends StatefulWidget {
  const GuidedBot({required this.onBack, super.key});
  final VoidCallback onBack;

  @override
  State<GuidedBot> createState() => _GuidedBotState();
}

class _GuidedBotState extends State<GuidedBot> {
  late final _client = ClientScope.of(context).client;
  final _question = FocusNode(debugLabel: 'the question', skipTraversal: true);
  final _line = FocusNode(debugLabel: 'the answer');
  final _folder = FocusNode(debugLabel: 'folder');
  final _face = FocusNode(debugLabel: 'more of the face');
  final _scroll = ScrollController();
  final _card = GlobalKey();
  final _bot = GlobalKey();
  final _typing = Typing();
  int _drawn = 0;

  /// The owner tried to go on from this question without what it needs.
  MakeStep? _tried;
  WorkPart? _part;
  MakeStep? _at;
  String? _refusal;
  late AppRoute? _from = BotPages.of(context).last;

  @override
  void dispose() {
    for (final node in [_question, _line, _folder, _face]) {
      node.dispose();
    }
    _typing.dispose();
    _scroll.dispose();
    super.dispose();
  }

  /// The open question goes to the eyes and to the screen reader, and what stopped it, at the foot of its card, to the
  /// eyes.
  void _follow(_Shows shows) {
    final at = shows.draft.at;
    final refusal = shows.stopped?.says;
    final opens = at != _at;
    if (!opens && (refusal == null || refusal == _refusal)) {
      _refusal = refusal;
      return;
    }
    _at = at;
    _refusal = refusal;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (opens) {
        final from = _from;
        _from = null;
        final node = switch (from) {
          FixedRoute.botFace when at == MakeStep.look => _face,
          FixedRoute.botFolder when at == MakeStep.folder && _folder.context != null => _folder,
          _ when context.shellWidth.beside && _hasLine(at) && hasPointer() => _line,
          _ => _question,
        };
        node.requestFocus();
      }
      _bringCard();
    });
  }

  static bool _hasLine(MakeStep step) => step == MakeStep.name || step == MakeStep.job;

  /// The open question whole on screen, or its start when it is taller than that. The bot stays over it while its face
  /// is chosen.
  void _bringCard() {
    final card = _card.currentContext?.findRenderObject();
    if (card is! RenderBox || !card.hasSize || !_scroll.hasClients) return;
    final box = _scroll.position.context.storageContext.findRenderObject()! as RenderBox;
    final top = card.localToGlobal(Offset.zero, ancestor: box).dy;
    final bottom = top + card.size.height;
    final bot = _bot.currentContext?.findRenderObject();
    final over = _at == MakeStep.look && !_isBeside && bot is RenderBox ? bot.size.height : 0.0;
    final foot = box.size.height;
    if (bottom <= foot - 12 && top >= over) return;
    final by = min(bottom - foot + 44, top - over - 8);
    final position = _scroll.position;
    position.jumpTo((position.pixels + by).clamp(position.minScrollExtent, position.maxScrollExtent));
  }

  bool _isBeside = false;

  void _change(BotDraft Function(BotDraft draft, double Function() random) next) {
    _client.changeDraft(next);
    if (_tried != null) setState(() => _tried = null);
  }

  void _open(WorkPart? part) => setState(() => _part = part);

  void _next() {
    final state = ClientScope.of(context).state;
    final draft = state.draft;
    if (draft == null) return;
    final at = draft.at;
    if (wrongWith(state, draft).any((wrong) => stepOf(wrong.field) == at)) {
      setState(() => _tried = at);
      if (_hasLine(at)) {
        _line.requestFocus();
      } else if (_folder.context != null) {
        _folder.requestFocus();
      }
      return;
    }
    _open(null);
    _change((draft, _) => goOn(draft));
  }

  void _make() {
    final state = ClientScope.of(context).state;
    final draft = state.draft;
    if (draft == null) return;
    final wrong = wrongWith(state, draft).firstOrNull;
    if (wrong != null) {
      final step = stepOf(wrong.field);
      _client.changeDraft((draft, _) => draft.copyWith(at: step));
      return setState(() => _tried = step);
    }
    _open(null);
    _client.makeBot(role: ideaOf(draft.job)?.does);
  }

  _Shows? _shows(ClientState state) {
    final draft = state.draft;
    if (draft == null) return null;
    final making = state.making;
    final stopped = switch (making?.status) {
      final Failed failed => failedText(state, making!.command, failed, MakePage.guided),
      _ => null,
    };
    String? wrong;
    if (stopped?.field case final field? when stepOf(field) == draft.at) {
      wrong = stopped!.says;
    } else if (_tried == draft.at) {
      final own = wrongWith(state, draft).where((wrong) => stepOf(wrong.field) == draft.at).firstOrNull;
      wrong = own == null ? null : wrongText(own, MakePage.guided);
    }
    return (
      draft: draft,
      isSending: making?.status is Sending,
      stopped: stopped,
      wrong: wrong,
      fresh: freshFolder(state, draft.job),
      existing: offers(state, AbilityKnown.existingFolders),
      edits: offers(state, AbilityKnown.editBots),
      can: workOffers(state),
    );
  }

  @override
  Widget build(BuildContext context) => ReadsFolders(
    paths: const [botsFolder],
    child: Select(
      _shows,
      builder: (context, shows, _) {
        if (shows == null) return const SizedBox.shrink();
        _follow(shows);
        return _page(context, shows);
      },
    ),
  );

  Widget _page(BuildContext context, _Shows shows) {
    final draft = shows.draft;
    final isSending = shows.isSending;
    final stays = draft.at == MakeStep.look;
    return MakeFrame(
      title: t.newBot.firstTitle,
      under: isSending ? t.newBot.making : null,
      back: t.newBot.back,
      onBack: widget.onBack,
      focused: false,
      scroll: _scroll,
      stays: stays,
      stage: stays ? (width: 104, height: 104, face: 96) : (width: 112, height: 100, face: 96),
      bot: (context, stage, {required two}) {
        _isBeside = two;
        return BotOnTop(
          key: _bot,
          look: draft.look,
          stage: stage,
          drawn: _drawn,
          state: isSending ? FoldieState.thinking : FoldieState.idle,
          typing: _typing,
          space: two
              ? const EdgeInsets.only(top: 8)
              : stays
              ? const EdgeInsets.fromLTRB(16, 6, 16, 8)
              : const EdgeInsets.fromLTRB(16, 2, 16, 12),
          name: BotCalled(name: draft.name, job: draft.job),
        );
      },
      fields: (context, {required two}) => Padding(
        padding: EdgeInsets.symmetric(horizontal: two ? 0 : 16),
        child: Center(
          heightFactor: 1,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 560),
            child: _questions(context, shows, two: two),
          ),
        ),
      ),
    );
  }

  Widget _questions(BuildContext context, _Shows shows, {required bool two}) {
    final draft = shows.draft;
    final at = draft.at;
    final words = t.newBot;
    final done = [
      for (final step in MakeStep.values)
        if (step != MakeStep.rest && step != at && draft.answered.contains(step)) step,
    ];
    final before = [
      for (final step in done)
        if (step.index < at.index) step,
    ];
    final after = [
      for (final step in done)
        if (step.index > at.index) step,
    ];
    final left = stepsLeft(draft);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (before.isNotEmpty) Padding(padding: const EdgeInsets.only(bottom: 12), child: _answered(shows, before)),
        _Card(
          key: _card,
          shows: shows,
          question: _question,
          children: _answers(context, shows, two: two),
        ),
        if (at != MakeStep.rest)
          Padding(
            padding: const EdgeInsets.fromLTRB(4, 12, 4, 0),
            child: Text(
              left.isEmpty ? words.thenOnlyCheck : words.then(words.list([for (final step in left) thingOf(step)])),
              style: TextStyles.hint.copyWith(color: context.talk.support),
            ),
          ),
        if (after.isNotEmpty) Padding(padding: const EdgeInsets.only(top: 12), child: _answered(shows, after)),
      ],
    );
  }

  Widget _answered(_Shows shows, List<MakeStep> steps) => _Answered(
    draft: shows.draft,
    fresh: shows.fresh,
    steps: steps,
    isOff: shows.isSending,
    onOpen: (step) {
      if (shows.isSending) return;
      _open(null);
      _change((draft, _) => draft.copyWith(at: step));
    },
  );

  /// The answers of the open question, and the button that goes on. Each brings its own room at the sides.
  List<Widget> _answers(BuildContext context, _Shows shows, {required bool two}) {
    final (:draft, :isSending, :stopped, :wrong, fresh: _, existing: _, edits: _, :can) = shows;
    final words = t.newBot;
    final at = draft.at;
    final name = spokenOf(draft);
    return [
      ...switch (at) {
        MakeStep.look => [_look(context, draft, two: two)],
        MakeStep.name => [
          _ideas(words.name.ideas, draft.name, (idea) => _change((draft, _) => draft.copyWith(name: idea))),
          _inCard(
            top: 12,
            LineField(
              key: const ValueKey(MakeStep.name),
              color: context.talk.background,
              aloud: words.name.asks,
              placeholder: words.name.other,
              value: draft.name,
              max: nameMax,
              near: nameNear,
              wrong: wrong,
              fixed: isSending,
              focusNode: _line,
              onChanged: (value) {
                _typing.typed();
                _change((draft, _) => draft.copyWith(name: value));
              },
              onEnter: _next,
            ),
          ),
        ],
        MakeStep.job => [
          _ideas(
            [for (final idea in words.job.ideas) idea.name],
            draft.job,
            (idea) => _change((draft, _) => draft.copyWith(job: idea)),
          ),
          _inCard(
            top: 12,
            LineField(
              key: const ValueKey(MakeStep.job),
              color: context.talk.background,
              aloud: words.job.asks(name),
              placeholder: words.job.other,
              value: draft.job,
              max: jobMax,
              near: jobNear,
              wrong: wrong,
              hint: ideaOf(draft.job)?.does ?? '',
              fixed: isSending,
              focusNode: _line,
              onChanged: (value) {
                _typing.typed();
                _change((draft, _) => draft.copyWith(job: value));
              },
              onEnter: _next,
            ),
          ),
        ],
        MakeStep.folder => _where(context, shows),
        MakeStep.rest => [
          Padding(
            padding: const EdgeInsets.only(top: 12),
            child: SheetRows.inCard(
              children: workFolds(
                work: draft.work,
                can: can,
                phrased: true,
                open: _part,
                onOpen: _open,
                onChange: (work) => _change((draft, _) => draft.copyWith(work: work)),
                ground: context.talk.balloon,
              ),
            ),
          ),
          if (stopped != null && stopped.field == null)
            _inCard(
              top: 14,
              Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                spacing: 4,
                children: [Trouble(stopped.says), Hint(stopped.what)],
              ),
            ),
        ],
      },
      _inCard(
        top: 14,
        at == MakeStep.rest
            ? MainButton(
                isSending
                    ? words.making
                    : stopped != null
                    ? words.again
                    : words.rest.make(name),
                busy: isSending,
                onPress: _make,
              )
            : MainButton(words.goOn, onPress: _next),
      ),
    ];
  }

  static Widget _inCard(Widget child, {required double top}) =>
      Padding(padding: EdgeInsets.fromLTRB(18, top, 18, 0), child: child);

  Widget _look(BuildContext context, BotDraft draft, {required bool two}) {
    void take(Look look) => _change((draft, _) => draft.copyWith(look: look));
    return _inCard(
      top: 14,
      FaceGround(
        option: context.talk.background,
        under: context.talk.balloon,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          spacing: 8,
          children: [
            FaceGrid(part: FacePart.shape, look: draft.look, onLook: take, wide: two),
            PaintGrid(look: draft.look, onLook: take, wide: two),
            SharedWidth(
              gap: 8,
              children: [
                SmallButton(
                  t.newBot.look.draw,
                  pic: Pic.die,
                  sides: 12,
                  onPress: () {
                    _change((draft, random) => draft.copyWith(look: drawnLook(draft.look, random)));
                    setState(() => _drawn++);
                  },
                ),
                SmallButton(
                  t.newBot.look.more,
                  sides: 12,
                  focusNode: _face,
                  onPress: () => RouterScope.of(context).go(FixedRoute.botFace, beside: context.shellWidth.beside),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  Widget _ideas(List<String> ideas, String value, ValueChanged<String> onTake) => _inCard(
    top: 14,
    Semantics(
      container: true,
      explicitChildNodes: true,
      label: t.newBot.ideas,
      child: SmallButtons(
        children: [
          for (final idea in ideas)
            SmallButton(idea, sides: 15, selected: sameName(idea, value), onPress: () => onTake(idea)),
        ],
      ),
    ),
  );

  List<Widget> _where(BuildContext context, _Shows shows) {
    final words = t.newBot.folder;
    final folder = shows.draft.folder;
    final wrong = shows.wrong;
    final ground = context.talk.background;
    return [
      Padding(
        padding: const EdgeInsets.fromLTRB(10, 10, 10, 0),
        child: Picks<bool>(
          label: words.asks(spokenOf(shows.draft)),
          value: folder is FreshPick,
          chosenColor: ground,
          picks: [
            Pick(value: true, name: words.fresh, says: writtenPath(shows.fresh)),
            if (shows.existing) Pick(value: false, name: words.existing, says: words.existingHint),
          ],
          onPick: (fresh) => _change((draft, _) => draft.copyWith(folder: (fresh ? const FreshPick() : null,))),
        ),
      ),
      if (folder is FreshPick) ...[
        if (wrong != null) _inCard(top: 8, Trouble(wrong)),
      ] else
        _inCard(
          top: 10,
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              FolderButton(
                focusNode: _folder,
                label: words.chosen(pickedAloud(folder)),
                wrong: wrong,
                ground: ground,
                onChoose: () => shows.isSending
                    ? null
                    : RouterScope.of(context).go(FixedRoute.botFolder, beside: context.shellWidth.beside),
                child: pickedFolder(folder),
              ),
              if (wrong == null) Touches(folder, ground: ground),
            ],
          ),
        ),
    ];
  }
}

/// The question about a field.
MakeStep stepOf(BotField field) => switch (field) {
  BotField.name => MakeStep.name,
  BotField.job => MakeStep.job,
  BotField.folder => MakeStep.folder,
};

/// What a question is about, inside a sentence.
String thingOf(MakeStep step) => switch (step) {
  MakeStep.look => t.newBot.things.look,
  MakeStep.name => t.newBot.things.name,
  MakeStep.job => t.newBot.things.job,
  MakeStep.folder => t.newBot.things.folder,
  MakeStep.rest => '',
};

/// The name of the bot inside a sentence, or null while there is none that fits in one.
String? spokenOf(BotDraft draft) => switch (spokenInDraft(draft)) {
  null => null,
  final name => named(name),
};

/// The card of the open question.
class _Card extends StatelessWidget {
  const _Card({required this.shows, required this.question, required this.children, super.key});
  final _Shows shows;
  final FocusNode question;
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final draft = shows.draft;
    final words = t.newBot;
    final name = spokenOf(draft);
    final isNamed = isGiven(draft.name);
    final (asks, hint) = switch (draft.at) {
      MakeStep.look when isNamed => (words.look.asksAgain(name), words.look.hintAgain),
      MakeStep.look => (words.look.asks, words.look.hint),
      MakeStep.name => (words.name.asks, words.name.hint),
      MakeStep.job => (words.job.asks(name), words.job.hint),
      MakeStep.folder => (words.folder.asks(name), words.folder.hint),
      MakeStep.rest => (words.rest.asks(name), shows.edits ? words.rest.hint : words.look.hintAgain),
    };
    final talk = context.talk;
    return Folded(
      color: talk.balloon,
      line: talk.border,
      flap: talk.fold,
      child: Padding(
        padding: const EdgeInsets.only(top: 16, bottom: 18),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(18, 0, 32, 0),
              child: Semantics(
                container: true,
                header: true,
                child: Focus(
                  focusNode: question,
                  child: Text(asks, style: TextStyles.question),
                ),
              ),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(18, 6, 18, 0),
              child: Text(hint, style: TextStyles.body),
            ),
            ...children,
          ],
        ),
      ),
    );
  }
}

/// What was answered, each with the way back to its question.
class _Answered extends StatelessWidget {
  const _Answered({
    required this.draft,
    required this.fresh,
    required this.steps,
    required this.isOff,
    required this.onOpen,
  });
  final BotDraft draft;
  final FolderPath fresh;
  final List<MakeStep> steps;
  final bool isOff;
  final ValueChanged<MakeStep> onOpen;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: t.newBot.answered,
      child: ClipRRect(
        borderRadius: const BorderRadius.all(Radius.circular(14)),
        child: ColoredBox(
          color: color.sheet,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (i, step) in steps.indexed) ...[
                if (i > 0)
                  ColoredBox(
                    color: color.divider,
                    child: const SizedBox(height: Sizes.border),
                  ),
                _row(context, step),
              ],
            ],
          ),
        ),
      ),
    );
  }

  Widget _row(BuildContext context, MakeStep step) {
    final words = t.newBot;
    final support = context.talk.support;
    final folder = draft.folder;
    final path = folder is PlacePick ? folder.path : fresh;
    final (part, answer, aloud) = switch (step) {
      MakeStep.look => (words.parts.look, Text(lookInWords(draft.look)), lookInWords(draft.look)),
      MakeStep.name => _written(words.parts.name, draft.name),
      MakeStep.job => _written(words.parts.job, draft.job),
      _ => (words.parts.folder, FolderTrail(path), spokenPath(path)),
    };
    return Press(
      onPress: () => onOpen(step),
      dim: isOff,
      label: '$part $aloud, ${words.change}',
      hoverColor: context.fold.color.hover,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: 46),
        child: Padding(
          padding: const EdgeInsets.fromLTRB(16, 7, 14, 7),
          child: Row(
            spacing: 10,
            children: [
              SizedBox(
                width: MediaQuery.textScalerOf(context).scale(54),
                child: Text(part, style: TextStyles.hint.copyWith(color: support)),
              ),
              Expanded(
                child: DefaultTextStyle.merge(style: TextStyles.strong, child: answer),
              ),
              PicIcon(Pic.pencil, size: 17, stroke: 1.9, color: support),
            ],
          ),
        ),
      ),
    );
  }

  static (String, Widget, String) _written(String part, String text) {
    final shown = displayName(tidy(text));
    return (part, Said(shown), shown);
  }
}

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState, ptBR;

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../shell/layout.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/icon.dart';
import '../../ui/page_buttons.dart';
import '../../ui/page_frame.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import '../new_bot/make_frame.dart';
import 'face_parts.dart';

typedef _Shows = ({Look look, String name, String job, bool paused});

/// The face of a bot, part by part: `BotFace.tsx`. What the owner chooses is there at once.
class BotFaceScreen extends StatefulWidget {
  const BotFaceScreen({this.editing, super.key});

  /// The bot it is the face of. Null: the one being made.
  final EditBotRoute? editing;

  @override
  State<BotFaceScreen> createState() => _BotFaceScreenState();
}

class _BotFaceScreenState extends State<BotFaceScreen> {
  /// From this width of the window on every part is in sight, with no tabs.
  static const _allFrom = 1280.0;

  FacePart _part = FacePart.shape;
  int _drawn = 0;

  _Shows? _shows(ClientState state) {
    if (widget.editing case EditBotRoute(:final botId)) {
      final edit = state.edit;
      final edited = edit?.botId == botId ? editedOf(state, edit!) : null;
      if (edited == null) return null;
      return (look: edited.look, name: edited.name, job: edited.job, paused: edited.bot.paused ?? false);
    }
    final draft = state.draft;
    return draft == null ? null : (look: draft.look, name: draft.name, job: draft.job, paused: false);
  }

  void _take(Look Function(Look now, double Function() random) next) {
    final client = ClientScope.of(context).client;
    if (widget.editing == null) {
      client.changeDraft((draft, random) => draft.copyWith(look: next(draft.look, random)));
    } else {
      client.changeEdit((edited, random) => BotChanges(look: next(edited.look, random)));
    }
  }

  void _draw() {
    _take(drawnLook);
    setState(() => _drawn++);
  }

  @override
  Widget build(BuildContext context) => KeyedSubtree(
    key: const ValueKey('the face of a bot'),
    child: Select(
      _shows,
      builder: (context, shows, _) {
        final back = RouterScope.of(context).up;
        return shows == null
            // It opens in a moment.
            ? PageFrame(title: t.face.title, back: t.newBot.back, onBack: back, child: const SizedBox.shrink())
            : _page(context, shows, back);
      },
    ),
  );

  Widget _page(BuildContext context, _Shows shows, VoidCallback back) {
    final (:look, :name, :job, :paused) = shows;
    final side = context.shellWidth.placesAside;
    final draw = t.newBot.look.draw;
    final done = MainButton(t.face.done, onPress: back, inHeader: side);
    return MakeFrame(
      title: t.face.title,
      back: t.newBot.back,
      onBack: back,
      stays: true,
      stage: (width: 104, height: 104, face: 96),
      aside: side
          ? Row(
              mainAxisSize: MainAxisSize.min,
              spacing: 12,
              children: [
                Flexible(
                  child: MainButton(
                    draw,
                    before: PicIcon(Pic.die, size: 18, color: context.talk.answerText),
                    faint: true,
                    inHeader: true,
                    onPress: _draw,
                  ),
                ),
                Flexible(child: done),
              ],
            )
          : IconButtonOf(Pic.die, label: draw, size: 22, onPress: _draw),
      foot: side ? null : done,
      bot: (context, stage, {required two}) => BotOnTop(
        look: look,
        stage: stage,
        drawn: _drawn,
        state: paused ? FoldieState.paused : FoldieState.idle,
        space: two ? const EdgeInsets.only(top: 26) : const EdgeInsets.fromLTRB(16, 6, 16, 8),
        name: BotCalled(name: name, job: job),
      ),
      fields: (context, {required two}) => _parts(context, look, two: two),
    );
  }

  Widget _parts(BuildContext context, Look look, {required bool two}) {
    void take(Look look) => _take((_, _) => look);
    final all = MediaQuery.widthOf(context) >= _allFrom;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (all)
            for (final each in FacePart.values)
              _Section(
                partTitle(each),
                first: each == FacePart.values.first,
                child: FaceGrid(part: each, look: look, onLook: take, wide: two),
              )
          else ...[
            _Tabs(part: _part, onPart: (part) => setState(() => _part = part)),
            const SizedBox(height: 10),
            Semantics(
              container: true,
              explicitChildNodes: true,
              role: SemanticsRole.tabPanel,
              label: partTitle(_part),
              child: FaceGrid(part: _part, look: look, onLook: take, wide: two),
            ),
          ],
          _Section(
            ptBR.partTitles.paint,
            child: PaintGrid(look: look, onLook: take, wide: two),
          ),
          _Section(
            ptBR.partTitles.temperament,
            child: TemperGrid(look: look, onLook: take),
          ),
        ],
      ),
    );
  }
}

class _Section extends StatelessWidget {
  const _Section(this.title, {required this.child, this.first = false});
  final String title;
  final Widget child;
  final bool first;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    children: [
      Padding(
        padding: EdgeInsets.fromLTRB(2, first ? 0 : 15, 2, 7),
        child: Semantics(header: true, child: Text(title, style: TextStyles.group)),
      ),
      child,
    ],
  );
}

/// The parts, one at a time. The Tab key comes to the one that is open, and the arrows go from one to the next.
class _Tabs extends StatefulWidget {
  const _Tabs({required this.part, required this.onPart});
  final FacePart part;
  final ValueChanged<FacePart> onPart;

  @override
  State<_Tabs> createState() => _TabsState();
}

class _TabsState extends State<_Tabs> {
  late final _nodes = [
    for (final part in FacePart.values) FocusNode(debugLabel: part.name, skipTraversal: part != widget.part),
  ];

  @override
  void didUpdateWidget(_Tabs old) {
    super.didUpdateWidget(old);
    for (final part in FacePart.values) {
      _nodes[part.index].skipTraversal = part != widget.part;
    }
  }

  @override
  void dispose() {
    for (final node in _nodes) {
      node.dispose();
    }
    super.dispose();
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    final by = switch (event.logicalKey) {
      LogicalKeyboardKey.arrowRight => 1,
      LogicalKeyboardKey.arrowLeft => -1,
      _ => 0,
    };
    if (by == 0) return KeyEventResult.ignored;
    if (event is! KeyUpEvent) {
      const parts = FacePart.values;
      final next = parts[(widget.part.index + by) % parts.length];
      widget.onPart(next);
      _nodes[next.index].requestFocus();
    }
    return KeyEventResult.handled;
  }

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onKeyEvent: _key,
      child: Semantics(
        container: true,
        explicitChildNodes: true,
        role: SemanticsRole.tabBar,
        label: t.face.parts,
        child: DecoratedBox(
          decoration: BoxDecoration(
            border: Border(bottom: BorderSide(color: talk.border)),
          ),
          child: Row(
            children: [
              for (final part in FacePart.values)
                Expanded(
                  child: Press(
                    kind: PressKind.tab,
                    selected: part == widget.part,
                    focusNode: _nodes[part.index],
                    focusColor: talk.strong,
                    onPress: () => widget.onPart(part),
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        border: Border(
                          bottom: BorderSide(
                            width: 3,
                            color: part == widget.part ? talk.strong : const Color(0x00000000),
                          ),
                        ),
                      ),
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(minHeight: Sizes.touch),
                        child: Center(
                          heightFactor: 1,
                          child: Text(
                            partTitle(part),
                            textAlign: TextAlign.center,
                            style: TextStyles.hintStrong.copyWith(
                              color: part == widget.part ? context.fold.color.text : talk.support,
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

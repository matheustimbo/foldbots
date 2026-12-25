import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldies_flutter/foldies_flutter.dart' show FoldieState;

import '../../routes/route.dart';
import '../../routes/router.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../ui/carry.dart';
import '../../ui/icon.dart';
import '../../ui/page_buttons.dart';
import '../../ui/page_frame.dart';
import '../../ui/press.dart';
import '../../words/words.dart';
import '../new_bot/controls.dart';
import '../new_bot/make_frame.dart';
import 'face_parts.dart';

typedef _Shows = ({Look look, bool paused});

/// The face of a bot, part by part: `BotFace.tsx`. What the owner chooses is there at once.
class BotFaceScreen extends StatefulWidget {
  const BotFaceScreen({this.editing, super.key});

  /// The bot it is the face of. Null: the one being made.
  final EditBotRoute? editing;

  @override
  State<BotFaceScreen> createState() => _BotFaceScreenState();
}

class _BotFaceScreenState extends State<BotFaceScreen> {
  final _random = math.Random();
  FacePart _part = FacePart.shape;

  /// What the owner picked here, before pressing "Pronto". Going back drops it.
  Look? _picked;

  _Shows? _shows(ClientState state) {
    if (widget.editing case EditBotRoute(:final botId)) {
      final edit = state.edit;
      final edited = edit?.botId == botId ? editedOf(state, edit!) : null;
      if (edited == null) return null;
      return (look: edited.look, paused: edited.bot.paused ?? false);
    }
    final draft = state.draft;
    return draft == null ? null : (look: draft.look, paused: false);
  }

  void _pick(Look Function(Look now, double Function() random) next, Look base) {
    final chosen = next(_picked ?? base, _random.nextDouble);
    setState(() => _picked = chosen);
  }

  void _commit(Look base, VoidCallback back) {
    final chosen = _picked;
    if (chosen != null && chosen != base) {
      final client = ClientScope.of(context).client;
      if (widget.editing == null) {
        client.changeDraft((draft, _) => draft.copyWith(look: chosen));
      } else {
        client.changeEdit((_, _) => BotChanges(look: chosen));
      }
    }
    back();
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
    final (look: base, :paused) = shows;
    final look = _picked ?? base;
    return MakeFrame(
      title: t.face.title,
      back: t.newBot.back,
      onBack: back,
      look: look,
      stays: true,
      foot: MainButton(t.face.done, onPress: () => _commit(base, back)),
      bot: BotOnTop(
        look: look,
        carries: (id: widget.editing?.botId.value ?? newBotFace, place: FacePlace.part),
        size: Sizes.faceFace,
        state: paused ? FoldieState.paused : FoldieState.idle,
        under: SmallButton(t.newBot.look.draw, pic: Pic.die, onPress: () => _pick(drawnLook, base)),
      ),
      fields: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          _Tabs(part: _part, onPart: (part) => setState(() => _part = part)),
          const SizedBox(height: 18),
          Semantics(
            container: true,
            explicitChildNodes: true,
            role: SemanticsRole.tabPanel,
            label: partTitle(_part),
            child: FaceGrid(part: _part, look: look, onLook: (next) => _pick((_, _) => next, base)),
          ),
        ],
      ),
    );
  }
}

/// The parts, one at a time. The Tab key comes to the one that is open, and the arrows go from one to the next.
class _Tabs extends StatefulWidget {
  const _Tabs({required this.part, required this.onPart});
  final FacePart part;
  final ValueChanged<FacePart> onPart;

  @override
  State<_Tabs> createState() => _TabsState();
}

class _TabsState extends State<_Tabs> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  late final _way = AnimationController(vsync: this, duration: Motion.tab, value: 1);
  final _row = GlobalKey();
  final _tabs = [for (final _ in FacePart.values) GlobalKey()];

  /// The tab that was open before.
  FacePart? _from;

  /// Where a tab stands in the row.
  Rect? _placeOf(FacePart part) {
    final tab = _tabs[part.index].currentContext?.findRenderObject();
    final row = _row.currentContext?.findRenderObject();
    if (tab is! RenderBox || row is! RenderBox || !tab.hasSize) return null;
    return tab.localToGlobal(Offset.zero, ancestor: row) & tab.size;
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  @override
  void didChangeAccessibilityFeatures() => whenReduced(() => _way.value = 1);

  late final _nodes = [
    for (final part in FacePart.values) FocusNode(debugLabel: part.name, skipTraversal: part != widget.part),
  ];

  @override
  void didUpdateWidget(_Tabs old) {
    super.didUpdateWidget(old);
    if (old.part != widget.part) {
      _from = old.part;
      _way.duration = Motion.of(context, Motion.tab);
      unawaited(_way.forward(from: 0));
      WidgetsBinding.instance.addPostFrameCallback((_) {
        final tab = _tabs[widget.part.index].currentContext;
        // Along the row, and not the page.
        if (tab != null && tab.mounted) {
          unawaited(Scrollable.of(tab).position.ensureVisible(tab.findRenderObject()!, alignment: 0.5));
        }
      });
    }
    for (final part in FacePart.values) {
      _nodes[part.index].skipTraversal = part != widget.part;
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _way.dispose();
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
    final small = MediaQuery.widthOf(context) <= 360;
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onKeyEvent: _key,
      child: DecoratedBox(
        decoration: BoxDecoration(
          border: Border(bottom: BorderSide(color: context.fold.color.edge)),
        ),
        child: LayoutBuilder(
          // Large letters do not fit side by side, and go under the edge.
          builder: (context, room) => SingleChildScrollView(
            scrollDirection: Axis.horizontal,
            child: ConstrainedBox(
              constraints: BoxConstraints(minWidth: room.maxWidth),
              child: CustomPaint(
                key: _row,
                foregroundPainter: _Underline(this, context.tint),
                child: Semantics(
                  container: true,
                  explicitChildNodes: true,
                  role: SemanticsRole.tabBar,
                  label: t.face.parts,
                  child: Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      for (final part in FacePart.values)
                        KeyedSubtree(
                          key: _tabs[part.index],
                          child: Press(
                            kind: PressKind.tab,
                            selected: part == widget.part,
                            focusNode: _nodes[part.index],
                            onPress: () => widget.onPart(part),
                            child: ConstrainedBox(
                              constraints: const BoxConstraints(minHeight: 45, minWidth: Sizes.touch),
                              child: Padding(
                                padding: const EdgeInsets.symmetric(horizontal: 4),
                                child: Center(
                                  widthFactor: 1,
                                  heightFactor: 1,
                                  child: Text(
                                    t.face.tabs[part.index],
                                    style: TextStyles.hint.copyWith(
                                      fontSize: small ? 12 : null,
                                      color: part == widget.part ? context.fold.color.text : context.talk.support,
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
            ),
          ),
        ),
      ),
    );
  }
}

/// The line under the open tab. It goes to the next one with a little of its own weight.
class _Underline extends CustomPainter {
  _Underline(this.tabs, this.color) : super(repaint: tabs._way);
  final _TabsState tabs;
  final Color color;

  static const _tall = 3.0;

  @override
  void paint(Canvas canvas, Size size) {
    final to = tabs._placeOf(tabs.widget.part);
    if (to == null) return;
    var (left, width) = (to.left, to.width);
    final from = tabs._from == null ? null : tabs._placeOf(tabs._from!);
    if (from != null && tabs._way.isAnimating) {
      final at = Motion.tabCurve.transform(tabs._way.value);
      final by = from.left - to.left;
      left += along(at, [(0, by), (0.48, by * 0.23 - 6), (0.78, -2 * by.sign), (1, 0)]);
      width *= along(at, [(0, from.width / to.width), (0.48, 1.25), (0.78, 0.97), (1, 1)]);
    }
    canvas.drawRRect(
      RRect.fromRectAndCorners(
        Rect.fromLTWH(left, size.height - _tall, width, _tall),
        topLeft: const Radius.circular(2),
        topRight: const Radius.circular(2),
      ),
      Paint()..color = color,
    );
  }

  @override
  bool? hitTest(Offset position) => false;

  @override
  bool shouldRepaint(_Underline old) => true;
}

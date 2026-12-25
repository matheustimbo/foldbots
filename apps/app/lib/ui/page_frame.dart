import 'dart:async';
import 'dart:math';

import 'package:flutter/widgets.dart';

import '../routes/router.dart';
import '../shell/layout.dart';
import '../theme/theme.dart';
import 'covered.dart';
import 'glass.dart';
import 'icon.dart';
import 'moved.dart';
import 'notice.dart';
import 'peek.dart';
import 'press.dart';
import 'round_button.dart';

/// A page over the list, or beside it: one column that scrolls under its header, and under what stands at its foot.
class PageFrame extends StatefulWidget {
  const PageFrame({
    required this.title,
    required this.back,
    required this.onBack,
    required this.child,
    this.face,
    this.under,
    this.foot,
    this.notice,
    this.scroll,
    this.scrollFocus,
    this.focused = true,
    super.key,
  });

  final String title;

  /// Before the title: the bot that the page is about.
  final Widget? face;

  /// Under the title, while something goes on.
  final String? under;

  /// What the arrow says.
  final String back;

  /// Null: what is above is beside it, and there is no arrow.
  final VoidCallback? onBack;

  /// Over the foot of the page: what the page is for. It is as wide as it needs, in the middle.
  final Widget? foot;

  /// What the app says above everything else, under what it says of the connection.
  final Widget? notice;
  final ScrollController? scroll;

  /// Of what scrolls: where the focus goes when what had it is gone, so that the keyboard still scrolls the page.
  final FocusNode? scrollFocus;

  /// The focus goes to the title as the page opens, unless something in it takes the focus.
  final bool focused;

  /// In a column of [Sizes.form] at most. A page that has a list of its own does without this frame.
  final Widget child;

  @override
  State<PageFrame> createState() => _PageFrameState();
}

class _PageFrameState extends State<PageFrame> with SingleTickerProviderStateMixin, WidgetsBindingObserver {
  /// A window with less height than this gives the page more of it.
  static const _low = 660.0;

  /// With less than this over a phone's keyboard, the foot leaves its room to the field.
  static const _lowest = 330.0;

  /// The least room at the sides, up to this width.
  static const _narrow = 360.0;
  static const _narrowSide = 14.0;

  /// How much of the header, under its button, only fades.
  static const _headFade = 26.0;

  final _title = FocusNode(debugLabel: 'the title of the page', skipTraversal: true);
  late final _comes = AnimationController(vsync: this, duration: Motion.inner, value: 1);

  /// 1: from the end side, as a page under another. -1: back from there.
  double _from = 1;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    onceHere(
      () => WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && widget.focused) _title.requestFocus();
      }),
    );
  }

  bool _isHere = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_isHere) return;
    _isHere = true;
    _begin();
  }

  /// Beside the list a page does not come from the side whole, as on a phone: what it has does, a little.
  void _begin() {
    final router = context.getInheritedWidgetOfExactType<RouterScope>()?.router;
    if (router == null || router.last == null || Motion.isReduced(context) || !context.shellWidth.beside) return;
    if (router.last!.parent == router.value) _from = -1;
    unawaited(_comes.forward(from: 0));
  }

  @override
  void didChangeAccessibilityFeatures() => whenReduced(() => _comes.value = 1);

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _comes.dispose();
    _title.dispose();
    super.dispose();
  }

  Drawn? _coming(double x, double y) {
    if (!_comes.isAnimating) return null;
    final left = 1 - Motion.reveal.transform(_comes.value);
    return (at: Matrix4.translationValues(x * _from * left, y * left, 0), alpha: 1 - 0.75 * left);
  }

  @override
  Widget build(BuildContext context) {
    final beside = context.shellWidth.beside;
    final low = MediaQuery.heightOf(context) <= _low;
    final ground = context.talk.background;
    final foot = widget.foot;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: widget.title,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: ground,
          border: beside
              ? Border(
                  left: BorderSide(color: context.fold.color.border, width: Sizes.border),
                )
              : null,
        ),
        child: LayoutBuilder(
          builder: (context, room) => _WhileWriting(
            when: room.maxHeight <= _lowest,
            builder: (context, gives) => CoveredPage(
              head: _head(context, beside: beside, low: low, width: room.maxWidth),
              headFade: Fades.form(color: ground),
              body: CoveredBy(
                builder: (context, covered) => _body(
                  context,
                  beside: beside,
                  head: covered.top - _headFade + 8,
                  // The header has its own room at the top, and the design more or less than its fade under it.
                  top:
                      covered.top -
                      _headFade +
                      (low
                          ? 15
                          : beside
                          ? 38
                          : 23),
                  foot: covered.foot,
                  width: room.maxWidth,
                ),
              ),
              foot: foot == null || gives ? null : _foot(context, foot, beside: beside, low: low),
              footFade: Fades.formFoot(color: ground),
            ),
          ),
        ),
      ),
    );
  }

  Widget _head(BuildContext context, {required bool beside, required bool low, required double width}) {
    final color = context.fold.color;
    final style = width <= _narrow ? TextStyles.title.copyWith(fontSize: 16) : TextStyles.title;
    return Padding(
      padding: EdgeInsets.fromLTRB(
        beside ? 24 : Sizes.headSide,
        MediaQuery.paddingOf(context).top + (low ? 6 : Sizes.headTop),
        beside ? 24 : Sizes.headSide,
        _headFade,
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Sizes.touch),
        child: Row(
          children: [
            SizedBox(
              width: Sizes.touch,
              child: switch (widget.onBack) {
                null => null,
                final onBack => BackArrow.round(label: widget.back, onPress: onBack),
              },
            ),
            Expanded(
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 6),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Row(
                      mainAxisAlignment: MainAxisAlignment.center,
                      spacing: 6,
                      children: [
                        ?widget.face,
                        Flexible(
                          child: Focus(
                            focusNode: _title,
                            child: Semantics(
                              header: true,
                              child: Text(
                                widget.title,
                                textAlign: TextAlign.center,
                                style: style.copyWith(color: color.text),
                              ),
                            ),
                          ),
                        ),
                      ],
                    ),
                    if (widget.under case final under?)
                      Semantics(
                        liveRegion: true,
                        child: Text(
                          under,
                          textAlign: TextAlign.center,
                          style: TextStyles.situation.copyWith(color: context.talk.support),
                        ),
                      ),
                  ],
                ),
              ),
            ),
            const SizedBox(width: Sizes.touch),
          ],
        ),
      ),
    );
  }

  Widget _body(
    BuildContext context, {
    required bool beside,
    required double head,
    required double top,
    required double foot,
    required double width,
  }) {
    final side = beside
        ? Sizes.formSideWide
        : width <= _narrow
        ? _narrowSide
        : Sizes.formSide;
    final safe = MediaQuery.paddingOf(context).bottom;
    final content = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // Beside the list, the list says it.
        if (!beside) const ConnectionBanner(),
        ?widget.notice,
        KeyedSubtree(key: const ValueKey('what the page has'), child: widget.child),
      ],
    );
    return FocusTraversalGroup(
      policy: ReadingOrderTraversalPolicy(requestFocusCallback: ClearOf.focus),
      child: CoveredScrollView(
        controller: widget.scroll,
        coveredTop: head,
        coveredFoot: foot == 0 ? safe + 8 : foot,
        padding: EdgeInsets.fromLTRB(side, top, side, foot == 0 ? 40 + safe : max(Sizes.formFoot + safe, foot + 10)),
        child: Center(
          heightFactor: 1,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: Sizes.form),
            child: Drawing(listens: _comes, as: (_) => _coming(21, 0), child: _focusable(content)),
          ),
        ),
      ),
    );
  }

  /// The focus of the page itself is in what scrolls, so that the keys scroll it.
  Widget _focusable(Widget child) => switch (widget.scrollFocus) {
    null => child,
    final node => Focus(focusNode: node, skipTraversal: true, includeSemantics: false, child: child),
  };

  Widget _foot(BuildContext context, Widget foot, {required bool beside, required bool low}) => Padding(
    padding: EdgeInsets.fromLTRB(
      19,
      25,
      19,
      MediaQuery.paddingOf(context).bottom +
          (low
              ? 7
              : beside
              ? 24
              : 16),
    ),
    child: Center(
      heightFactor: 1,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: Sizes.form),
        child: Drawing(listens: _comes, as: (_) => _coming(0, 9), child: foot),
      ),
    ),
  );
}

/// Whether the owner writes in a field of the page, asked only [when] that matters.
class _WhileWriting extends StatelessWidget {
  const _WhileWriting({required this.when, required this.builder});
  final bool when;
  final Widget Function(BuildContext context, bool writes) builder;

  @override
  Widget build(BuildContext context) => when
      ? ListenableBuilder(
          listenable: FocusManager.instance,
          builder: (context, _) => builder(
            context,
            FocusManager.instance.primaryFocus?.context?.findAncestorStateOfType<EditableTextState>() != null,
          ),
        )
      : builder(context, false);
}

/// The way back of a page, in its header. On iOS a drag of the page does the same, and finds it here.
class BackArrow extends StatelessWidget {
  const BackArrow.round({required this.label, required this.onPress, super.key});
  final String label;
  final VoidCallback onPress;

  /// What the arrow of the page in [context] does now. Null: it has none.
  static VoidCallback? under(BuildContext context) {
    VoidCallback? found;
    void look(Element element) {
      if (found != null) return;
      if (element.widget case final BackArrow arrow) {
        found = arrow.onPress;
      } else {
        element.visitChildren(look);
      }
    }

    context.visitChildElements(look);
    return found;
  }

  @override
  Widget build(BuildContext context) => RoundButton(Pic.back, label: label, onPress: onPress);
}

/// A button that is only a picture, in the room of a finger. [label] is what it says aloud.
class IconButtonOf extends StatelessWidget {
  const IconButtonOf(
    this.pic, {
    required this.label,
    required this.onPress,
    this.size = 24,
    this.stroke = 2,
    this.width = Sizes.touch,
    this.focusColor,
    this.focusNode,
    this.color,
    super.key,
  });
  final Pic pic;
  final String label;
  final VoidCallback onPress;
  final double size;
  final double stroke;
  final double width;
  final Color? focusColor;
  final FocusNode? focusNode;
  final Color? color;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    label: label,
    focusColor: focusColor,
    focusNode: focusNode,
    radius: const BorderRadius.all(Radius.circular(12)),
    child: SizedBox(
      width: width,
      height: Sizes.touch,
      child: Center(
        child: PicIcon(pic, size: size, stroke: stroke, color: color),
      ),
    ),
  );
}

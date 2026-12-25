import 'dart:math';

import 'package:flutter/widgets.dart';

import '../shell/layout.dart';
import '../theme/theme.dart';
import 'icon.dart';
import 'notice.dart';
import 'peek.dart';
import 'press.dart';
import 'round_button.dart';
import 'stays_beside.dart';

/// A page over the list, or beside it: its header, what scrolls, and what stays at its foot.
class PageFrame extends StatefulWidget {
  const PageFrame({
    required this.title,
    required this.back,
    required this.onBack,
    required this.child,
    this.under,
    this.aside,
    this.foot,
    this.notice,
    this.scroll,
    this.scrollFocus,
    this.focused = true,
    this.top,
    this.topStays = false,
    super.key,
  });

  final String title;

  /// Under the title, while something goes on.
  final String? under;

  /// What the arrow says.
  final String back;

  /// Null: what is above is beside it, and there is no arrow.
  final VoidCallback? onBack;

  /// At the end of the header, in three fifths of it at most. It brings the space before it.
  final Widget? aside;
  final Widget? foot;

  /// What the app says above everything else, under what it says of the connection.
  final Widget? notice;
  final ScrollController? scroll;

  /// Of what scrolls: where the focus goes when what had it is gone, so that the keyboard still scrolls the page.
  final FocusNode? scrollFocus;

  /// The focus goes to the title as the page opens, unless something in it takes the focus.
  final bool focused;

  /// What the page is about, such as the bot that it makes: over [child], or beside it with [hasTwoColumns], where it
  /// stays in sight while [child] scrolls.
  final Widget? top;

  /// [top] stays in sight also when it is over [child], on the ground of the page.
  final bool topStays;

  /// In a column of 680 at most, or of 560 beside [top]. A page that has a list of its own does without this frame.
  final Widget child;

  /// Whether the page that this is in has room for its [top] beside its [child].
  static bool hasTwoColumns(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<_Columns>()?.two ?? false;

  @override
  State<PageFrame> createState() => _PageFrameState();
}

class _PageFrameState extends State<PageFrame> {
  static const _column = 680.0;

  /// The two columns, from this width of the page on.
  static const _twoFrom = 800.0;
  static const _topColumn = 290.0;
  static const _childColumn = 560.0;
  static const _between = 24.0;

  final _title = FocusNode(debugLabel: 'the title of the page', skipTraversal: true);

  /// They keep what is in them as the page goes from one column to two, or gets a top.
  final _topKey = GlobalKey();
  final _childKey = GlobalKey();

  @override
  void initState() {
    super.initState();
    onceHere(
      () => WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && widget.focused) _title.requestFocus();
      }),
    );
  }

  @override
  void dispose() {
    _title.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final talk = context.talk;
    final beside = context.shellWidth.beside;
    final safe = MediaQuery.paddingOf(context);
    final line = BorderSide(color: color.border, width: Sizes.border);
    return Semantics(
      container: true,
      explicitChildNodes: true,
      label: widget.title,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: talk.background,
          border: beside ? Border(left: line) : null,
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            DecoratedBox(
              decoration: BoxDecoration(
                color: talk.top,
                border: Border(bottom: line),
              ),
              child: ConstrainedBox(
                constraints: BoxConstraints(minHeight: (beside ? Sizes.talkTopWide : Sizes.talkTop) + safe.top),
                child: LayoutBuilder(
                  builder: (context, room) => Padding(
                    padding: EdgeInsets.fromLTRB(
                      beside ? 16 : (widget.onBack == null ? 16 : 2),
                      4 + safe.top,
                      beside ? 16 : 12,
                      4,
                    ),
                    child: Row(
                      children: [
                        if (widget.onBack case final onBack?)
                          Transform.translate(
                            offset: Offset(beside ? -12 : 0, 0),
                            child: BackArrow(label: widget.back, onPress: onBack, width: 46),
                          ),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Focus(
                                focusNode: _title,
                                child: Semantics(
                                  header: true,
                                  child: Text(widget.title, style: TextStyles.title.copyWith(color: color.text)),
                                ),
                              ),
                              if (widget.under case final under?)
                                Semantics(
                                  liveRegion: true,
                                  child: Text(under, style: TextStyles.situation.copyWith(color: talk.support)),
                                ),
                            ],
                          ),
                        ),
                        if (widget.aside case final aside?)
                          ConstrainedBox(
                            constraints: BoxConstraints(maxWidth: room.maxWidth * 0.6),
                            child: aside,
                          ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
            Expanded(
              child: widget.top == null
                  ? _scrolls(beside, safe)
                  : LayoutBuilder(
                      builder: (context, room) {
                        final two = room.maxWidth >= _twoFrom;
                        return _Columns(
                          two: two,
                          child: _withTop(room.maxWidth, beside, safe, two: two),
                        );
                      },
                    ),
            ),
            if (widget.foot case final foot?)
              DecoratedBox(
                decoration: BoxDecoration(border: Border(top: line)),
                child: Padding(padding: EdgeInsets.fromLTRB(16, 10, 16, 12 + safe.bottom), child: foot),
              ),
          ],
        ),
      ),
    );
  }

  double _under(EdgeInsets safe) => 20 + (widget.foot == null ? safe.bottom : 0);

  /// The focus of the page itself is in what scrolls, so that the keys scroll it.
  Widget _focusable(Widget child) => switch (widget.scrollFocus) {
    null => child,
    final node => Focus(focusNode: node, skipTraversal: true, includeSemantics: false, child: child),
  };

  Widget _scrolls(bool beside, EdgeInsets safe) => SingleChildScrollView(
    controller: widget.scroll,
    padding: EdgeInsets.only(top: beside ? 18 : 12, bottom: _under(safe)),
    child: _focusable(
      Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          // Beside the list, the list says it.
          if (!beside) const ConnectionBanner(),
          ?widget.notice,
          Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: _column),
              child: KeyedSubtree(key: _childKey, child: widget.child),
            ),
          ),
        ],
      ),
    ),
  );

  Widget _withTop(double width, bool beside, EdgeInsets safe, {required bool two}) {
    final top = KeyedSubtree(key: _topKey, child: widget.top!);
    final child = _focusable(KeyedSubtree(key: _childKey, child: widget.child));
    Widget centered(Widget child) => Center(
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: _column),
        child: SizedBox(width: double.infinity, child: child),
      ),
    );
    final childWidth = min(_childColumn, width - _topColumn - _between);
    return CustomScrollView(
      controller: widget.scroll,
      slivers: [
        // What stays goes up to the header, and brings its own space.
        if (two || !widget.topStays) SliverPadding(padding: EdgeInsets.only(top: beside ? 18 : 12)),
        SliverToBoxAdapter(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [if (!beside) const ConnectionBanner(), ?widget.notice],
          ),
        ),
        if (two)
          SliverPadding(
            padding: EdgeInsets.symmetric(horizontal: (width - _topColumn - _between - childWidth) / 2),
            sliver: StaysBeside(stays: top, width: _topColumn, gap: _between, child: child),
          )
        else ...[
          if (widget.topStays)
            PinnedHeaderSliver(
              child: ColoredBox(color: context.talk.background, child: centered(top)),
            )
          else
            SliverToBoxAdapter(child: centered(top)),
          SliverToBoxAdapter(child: centered(child)),
        ],
        SliverPadding(padding: EdgeInsets.only(bottom: _under(safe))),
      ],
    );
  }
}

/// Whether the page has two columns, for what is in it.
class _Columns extends InheritedWidget {
  const _Columns({required this.two, required super.child});
  final bool two;

  @override
  bool updateShouldNotify(_Columns old) => old.two != two;
}

/// The way back of a page, in its header. On iOS a drag of the page does the same, and finds it here.
class BackArrow extends StatelessWidget {
  const BackArrow({required this.label, required this.onPress, this.width = Sizes.touch, super.key}) : isRound = false;

  /// On glass, over what scrolls.
  const BackArrow.round({required this.label, required this.onPress, super.key}) : width = Sizes.touch, isRound = true;
  final bool isRound;
  final String label;
  final VoidCallback onPress;
  final double width;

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
  Widget build(BuildContext context) => isRound
      ? RoundButton(Pic.back, label: label, onPress: onPress)
      : IconButtonOf(Pic.arrowLeft, label: label, onPress: onPress, size: 23, width: width);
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

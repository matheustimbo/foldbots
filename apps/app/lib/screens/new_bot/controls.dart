import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/asking.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';

/// What the pages about one bot are made of. They are of this group of screens until another one needs them.

const _radius = BorderRadius.all(Radius.circular(12));

/// What a page is for, at its foot or at the end of its header.
class MainButton extends StatelessWidget {
  const MainButton(
    this.says, {
    required this.onPress,
    this.pic,
    this.faint = false,
    this.busy = false,
    this.low = false,
    super.key,
  }) : _asking = null,
       _onConfirm = null,
       _onAsk = null;

  /// One that asks before it does what cannot be taken back.
  const MainButton.asks(
    this.says, {
    required Asking this._asking,
    required VoidCallback this._onConfirm,
    this._onAsk,
    this.busy = false,
    this.low = false,
    super.key,
  }) : onPress = _nothing,
       pic = null,
       faint = false;

  static void _nothing() {}

  final String says;
  final VoidCallback onPress;
  final Pic? pic;

  /// Something still misses.
  final bool faint;

  /// It is being done: a press does nothing.
  final bool busy;

  /// In a header.
  final bool low;
  final Asking? _asking;
  final VoidCallback? _onConfirm;
  final VoidCallback? _onAsk;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final color = context.fold.color;
    final asks = _asking?.isAsking ?? false;
    final ink = asks
        ? color.stoppedTalk
        : faint || busy
        ? talk.answerText
        : talk.strongText;
    final ground = asks
        ? null
        : faint || busy
        ? color.plate
        : talk.strong;
    final face = _Face(
      says: says,
      ink: ink,
      ring: asks ? color.stoppedTalk : null,
      pic: pic,
      busy: busy,
      least: low ? Sizes.touch : 50,
      sides: 18,
      wide: !low,
    );
    if (_asking case final asking?) {
      return AskPress(
        asking: asking,
        onConfirm: _onConfirm!,
        onAsk: _onAsk,
        color: ground,
        radius: _radius,
        child: face,
      );
    }
    return Press(
      onPress: () => busy ? null : onPress(),
      dim: busy,
      color: ground,
      radius: _radius,
      focusOutside: true,
      child: face,
    );
  }
}

/// A smaller act, beside others like it.
class SmallButton extends StatelessWidget {
  const SmallButton(
    this.says, {
    required this.onPress,
    this.pic,
    this.off = false,
    this.selected,
    this.sides = 16,
    this.focusNode,
    super.key,
  });
  final String says;
  final VoidCallback onPress;
  final Pic? pic;

  /// It does nothing for now.
  final bool off;

  /// It is the one that was taken, of a few.
  final bool? selected;
  final double sides;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final taken = selected ?? false;
    return Press(
      onPress: () => off ? null : onPress(),
      dim: off,
      selected: selected,
      focusNode: focusNode,
      color: taken ? talk.strong : context.fold.color.plate,
      radius: _radius,
      child: _Face(says: says, ink: taken ? talk.strongText : talk.answerText, pic: pic, sides: sides),
    );
  }
}

/// An act inside a row that opened, as wide as it.
class FoldButton extends StatelessWidget {
  const FoldButton(this.says, {required this.onPress, this.quiet = false, super.key});
  final String says;
  final VoidCallback onPress;

  /// The way out, with no ground of its own.
  final bool quiet;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    color: quiet ? null : context.fold.color.removeButton,
    radius: _radius,
    child: _Face(says: says, ink: context.talk.answerText, least: quiet ? Sizes.touch : Sizes.answer, wide: true),
  );
}

/// The face of one that asks, inside a row that opened.
class FoldAskFace extends StatelessWidget {
  const FoldAskFace(this.says, {required this.asks, this.busy = false, super.key});
  final String says;
  final bool asks;
  final bool busy;

  @override
  Widget build(BuildContext context) {
    final stopped = context.fold.color.stoppedTalk;
    return _Face(
      says: says,
      ink: asks ? stopped : context.talk.answerText,
      ring: asks ? stopped : null,
      busy: busy,
      least: Sizes.answer,
      wide: true,
    );
  }
}

/// Words alone, that act.
class QuietButton extends StatelessWidget {
  const QuietButton(this.says, {required this.onPress, super.key});
  final String says;
  final VoidCallback onPress;

  @override
  Widget build(BuildContext context) => Press(
    onPress: onPress,
    radius: _radius,
    child: QuietFace(says, ink: context.fold.color.text),
  );
}

class QuietFace extends StatelessWidget {
  const QuietFace(this.says, {required this.ink, this.ring, super.key});
  final String says;
  final Color ink;
  final Color? ring;

  @override
  Widget build(BuildContext context) => _Face(says: says, ink: ink, ring: ring, sides: 10);
}

class _Face extends StatelessWidget {
  const _Face({
    required this.says,
    required this.ink,
    this.ring,
    this.pic,
    this.busy = false,
    this.least = Sizes.touch,
    this.sides = 14,
    this.wide = false,
  });
  final String says;
  final Color ink;
  final Color? ring;
  final Pic? pic;
  final bool busy;
  final double least;
  final double sides;
  final bool wide;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      borderRadius: _radius,
      border: ring == null ? null : Border.all(color: ring!, width: 2),
    ),
    child: ConstrainedBox(
      constraints: BoxConstraints(minHeight: least, minWidth: wide ? double.infinity : 0),
      child: Padding(
        padding: EdgeInsets.symmetric(horizontal: sides, vertical: 6),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          mainAxisAlignment: MainAxisAlignment.center,
          spacing: 9,
          children: [
            if (busy) const Dots(),
            if (pic case final pic?) PicIcon(pic, size: 18, color: ink),
            Flexible(
              child: Text(
                says,
                style: TextStyles.strong.copyWith(color: ink),
                textAlign: TextAlign.center,
              ),
            ),
          ],
        ),
      ),
    ),
  );
}

/// Small buttons in lines.
class SmallButtons extends StatelessWidget {
  const SmallButtons({required this.children, this.centred = false, super.key});
  final List<Widget> children;
  final bool centred;

  @override
  Widget build(BuildContext context) => Wrap(
    spacing: 8,
    runSpacing: 8,
    alignment: centred ? WrapAlignment.center : WrapAlignment.start,
    children: children,
  );
}

/// What is no bot has a neutral plate: the colour stays with them.
class Plate extends StatelessWidget {
  const Plate(this.pic, {super.key});
  final Pic pic;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: context.fold.color.plate,
      borderRadius: const BorderRadius.all(Radius.circular(10)),
    ),
    child: SizedBox.square(
      dimension: 36,
      child: Center(child: PicIcon(pic, size: 21, stroke: 1.8, color: context.talk.answerText)),
    ),
  );
}

/// Rows on one sheet, with a line between them.
class SheetRows extends StatelessWidget {
  const SheetRows({required this.children, this.inCard = false, super.key});
  final List<Widget> children;

  /// Across a card, with no sheet of its own.
  final bool inCard;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final rows = Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (i, each) in children.indexed) ...[
          if (i > 0)
            Padding(
              padding: EdgeInsets.only(left: inCard ? 68 : Sizes.rowTextStart, right: inCard ? 0 : 12),
              child: ColoredBox(
                color: color.divider,
                child: const SizedBox(height: Sizes.border),
              ),
            ),
          each,
        ],
      ],
    );
    if (inCard) {
      final line = BorderSide(color: context.talk.border, width: Sizes.border);
      return DecoratedBox(
        decoration: BoxDecoration(
          border: Border(top: line, bottom: line),
        ),
        child: rows,
      );
    }
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: Sizes.sheetMargin),
      child: ClipRRect(
        borderRadius: const BorderRadius.all(Radius.circular(Sizes.sheetRadius)),
        child: ColoredBox(color: color.sheet, child: rows),
      ),
    );
  }
}

/// One of the [SheetRows]: a plate, a name, and what is said of it.
class SheetRow extends StatelessWidget {
  const SheetRow({
    required this.pic,
    required this.name,
    required this.onPress,
    this.says,
    this.end,
    this.off = false,
    this.expanded,
    this.focusNode,
    this.inCard = false,
    super.key,
  });
  final Pic pic;
  final Widget name;
  final Widget? says;
  final Widget? end;
  final VoidCallback onPress;
  final bool off;
  final bool? expanded;
  final FocusNode? focusNode;
  final bool inCard;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final support = context.talk.support;
    return Press(
      onPress: onPress,
      dim: off,
      expanded: expanded,
      focusNode: focusNode,
      hoverColor: off ? null : color.hover,
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Sizes.row),
        child: Padding(
          padding: EdgeInsets.fromLTRB(inCard ? 18 : 13, 7, inCard ? 14 : 12, 7),
          child: Row(
            children: [
              Plate(pic),
              SizedBox(width: inCard ? 14 : 18),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    DefaultTextStyle.merge(
                      style: off
                          ? TextStyles.body.copyWith(color: support)
                          : TextStyles.strong.copyWith(color: color.text),
                      child: name,
                    ),
                    if (says case final says?)
                      DefaultTextStyle.merge(
                        style: TextStyles.hint.copyWith(color: color.hintStrong),
                        child: says,
                      ),
                  ],
                ),
              ),
              if (end case final end?) Padding(padding: const EdgeInsets.only(left: 10), child: end),
            ],
          ),
        ),
      ),
    );
  }
}

/// A row that opens on what is under it.
class Fold extends StatefulWidget {
  const Fold({
    required this.pic,
    required this.name,
    required this.isOpen,
    required this.onToggle,
    required this.child,
    this.says,
    this.locked = false,
    this.inCard = false,
    super.key,
  });
  final Pic pic;
  final String name;
  final Widget? says;

  /// It opens on why it cannot change now.
  final bool locked;
  final bool isOpen;
  final VoidCallback onToggle;

  /// Null: rows of its own come under it.
  final Widget? child;
  final bool inCard;

  @override
  State<Fold> createState() => FoldState();
}

class FoldState extends State<Fold> {
  final row = FocusNode(debugLabel: 'a row that opens');

  /// The focus is on something in it. One that goes away takes the focus with it, and says nothing.
  bool _holds = false;

  @override
  void initState() {
    super.initState();
    FocusManager.instance.addListener(_focusMoved);
  }

  void _focusMoved() {
    // With nothing focused, the scope around it has the focus.
    if (!_holds || FocusManager.instance.primaryFocus is! FocusScopeNode) return;
    _holds = false;
    row.requestFocus();
  }

  @override
  void didUpdateWidget(Fold oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.isOpen && !oldWidget.isOpen) bringUp();
  }

  /// It is in view, with what it opened.
  void bringUp() => WidgetsBinding.instance.addPostFrameCallback((_) {
    if (mounted) bringIntoView(context);
  });

  @override
  void dispose() {
    FocusManager.instance.removeListener(_focusMoved);
    row.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final support = context.talk.support;
    final arrow = AnimatedRotation(
      turns: widget.isOpen ? 0.25 : 0,
      duration: Motion.of(context, const Duration(milliseconds: 180)),
      child: PicIcon(Pic.chevronRight, size: 18, stroke: 2.2, color: support),
    );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SheetRow(
          pic: widget.pic,
          name: Text(widget.name),
          says: widget.says,
          expanded: widget.isOpen,
          focusNode: row,
          onPress: widget.onToggle,
          inCard: widget.inCard,
          end: widget.locked
              ? Row(
                  mainAxisSize: MainAxisSize.min,
                  spacing: 6,
                  children: [
                    PicIcon(Pic.lock, size: 17, color: support),
                    arrow,
                  ],
                )
              : arrow,
        ),
        if (widget.child case final child? when widget.isOpen)
          Padding(
            padding: const EdgeInsets.fromLTRB(10, 0, 10, 12),
            child: SoftBox(
              color: widget.inCard ? context.talk.background : null,
              child: Focus(
                canRequestFocus: false,
                skipTraversal: true,
                onFocusChange: (inside) {
                  if (inside || FocusManager.instance.primaryFocus is! FocusScopeNode) _holds = inside;
                },
                child: child,
              ),
            ),
          ),
      ],
    );
  }
}

/// Moves what scrolls by no more than it takes for [context]'s box to be whole on it.
void bringIntoView(BuildContext context) {
  for (final policy in [
    ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
    ScrollPositionAlignmentPolicy.keepVisibleAtStart,
  ]) {
    Scrollable.ensureVisible(context, alignmentPolicy: policy).ignore();
  }
}

/// Small print on a ground of its own.
class SoftBox extends StatelessWidget {
  const SoftBox({required this.child, this.color, super.key});
  final Widget child;
  final Color? color;

  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(color: color ?? context.fold.color.hover, borderRadius: _radius),
    child: Padding(padding: const EdgeInsets.fromLTRB(14, 12, 14, 14), child: child),
  );
}

/// What stopped the owner, over all the fields.
class NotMade extends StatelessWidget {
  const NotMade({required this.children, super.key});
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.fromLTRB(10, 0, 10, 6),
    child: DecoratedBox(
      decoration: BoxDecoration(
        color: context.fold.color.sheet,
        borderRadius: const BorderRadius.all(Radius.circular(14)),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, spacing: 4, children: children),
      ),
    ),
  );
}

/// A sentence in small print, with its first words heavier.
class Hint extends StatelessWidget {
  const Hint(this.says, {this.first, this.color, super.key});
  final String says;
  final String? first;
  final Color? color;

  @override
  Widget build(BuildContext context) => Text.rich(
    TextSpan(
      children: [
        if (first case final first?) TextSpan(text: '$first ', style: TextStyles.hintStrong),
        TextSpan(text: says),
      ],
    ),
    style: TextStyles.hint.copyWith(color: color),
  );
}

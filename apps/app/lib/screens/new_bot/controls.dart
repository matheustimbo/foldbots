import 'package:flutter/widgets.dart';

import '../../theme/theme.dart';
import '../../ui/asking.dart';
import '../../ui/card.dart';
import '../../ui/icon.dart';
import '../../ui/press.dart';

/// What the pages about one bot are made of. They are of this group of screens until another one needs them.

const _radius = BorderRadius.all(Radius.circular(12));

/// Of what acts inside a row that opened.
const foldRadius = _radius;

/// A smaller act, beside others like it.
class SmallButton extends StatelessWidget {
  const SmallButton(
    this.says, {
    required this.onPress,
    this.pic,
    this.off = false,
    this.selected,
    this.sides = 16,
    this.least = Sizes.touch,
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
  final double least;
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
      child: _Face(says: says, ink: taken ? talk.strongText : talk.answerText, pic: pic, sides: sides, least: least),
    );
  }
}

/// What a row that opened offers, one under the other.
class FoldActions extends StatelessWidget {
  const FoldActions({required this.children, super.key});
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(top: 13),
    child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, spacing: 4, children: children),
  );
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
            if (busy) Dots(color: ink),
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

/// An [AskPress] that stays in its place, with the focus, while what it did goes on. A screen reader then hears [busy],
/// off. What it looks like, and that a press does nothing, is for who makes [child].
///
/// STAND-IN: an `AskPress` has no `dim`.
class AskOrBusy extends StatefulWidget {
  const AskOrBusy({required this.busy, required this.child, super.key});

  /// Null: nothing goes on.
  final String? busy;
  final AskPress child;

  @override
  State<AskOrBusy> createState() => _AskOrBusyState();
}

class _AskOrBusyState extends State<AskOrBusy> {
  bool _focused = false;

  @override
  Widget build(BuildContext context) {
    final busy = widget.busy;
    final isBusy = busy != null;
    return Focus(
      canRequestFocus: false,
      skipTraversal: true,
      includeSemantics: false,
      onFocusChange: (focused) => setState(() => _focused = focused),
      child: Semantics(
        container: isBusy,
        button: isBusy ? true : null,
        enabled: isBusy ? false : null,
        focusable: isBusy ? true : null,
        focused: isBusy ? _focused : null,
        label: busy,
        child: ExcludeSemantics(excluding: isBusy, child: widget.child),
      ),
    );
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

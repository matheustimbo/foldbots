import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'card.dart';
import 'press.dart';

/// The button that a page or a card is for. The space above it is the page's.
class MainButton extends StatelessWidget {
  const MainButton(
    this.says, {
    required this.onPress,
    this.before,
    this.faint = false,
    this.busy = false,
    this.fades = true,
    this.off = false,
    this.inHeader = false,
    this.label,
    this.focusNode,
    super.key,
  });

  final String says;
  final VoidCallback onPress;

  /// Before the words: an icon, or a `TimeRing`. It has their colour.
  final Widget? before;

  /// Something is missing. It can still be pressed, and then the page says what.
  final bool faint;

  /// What it does goes on: dots before the words, and a press does nothing.
  final bool busy;

  /// Its ground is faint while it is [busy] or [off]. In a card it keeps its colour.
  final bool fades;

  /// A press does nothing.
  final bool off;

  /// At the end of the header of a page, and as wide as its words.
  final bool inHeader;
  final String? label;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final dim = busy || off;
    final look = dim && fades || faint ? MainLook.faint : MainLook.strong;
    final ground = look._ground(context);
    return Press(
      onPress: dim ? () {} : onPress,
      dim: dim,
      label: label,
      focusNode: focusNode,
      focusOutside: true,
      radius: MainFace.radius,
      color: ground,
      // As the brightness of 1.1 that the React app gives it.
      hoverColor: dim ? null : _brighter(ground!),
      child: MainFace(
        says,
        look: look,
        painted: false,
        inHeader: inHeader,
        before: busy ? Dots(color: look._text(context)) : before,
      ),
    );
  }
}

Color _brighter(Color color) {
  double up(double part) => (part * 1.1).clamp(0, 1);
  return color.withValues(red: up(color.r), green: up(color.g), blue: up(color.b));
}

enum MainLook {
  strong,
  faint,

  /// It asks whether to do what cannot be taken back.
  asks;

  Color? _ground(BuildContext context) => switch (this) {
    strong => context.talk.strong,
    faint => context.fold.color.plate,
    asks => null,
  };

  Color _text(BuildContext context) => switch (this) {
    strong => context.talk.strongText,
    faint => context.talk.answerText,
    asks => context.fold.color.stoppedTalk,
  };
}

/// The look of a [MainButton], for a press of another kind: an `AskPress`, or a `Confirm.custom`.
class MainFace extends StatelessWidget {
  const MainFace(
    this.says, {
    this.look = MainLook.strong,
    this.before,
    this.inHeader = false,
    this.painted = true,
    super.key,
  });

  static const radius = BorderRadius.all(Radius.circular(12));

  final String says;
  final MainLook look;
  final Widget? before;
  final bool inHeader;

  /// It paints its own ground, and not what is around it.
  final bool painted;

  @override
  Widget build(BuildContext context) {
    final style = TextStyles.strong.copyWith(color: look._text(context));
    return DecoratedBox(
      decoration: BoxDecoration(
        color: painted ? look._ground(context) : null,
        borderRadius: radius,
        border: look == MainLook.asks ? Border.all(color: context.fold.color.stoppedTalk, width: 2) : null,
      ),
      child: ConstrainedBox(
        constraints: BoxConstraints(minHeight: inHeader ? Sizes.touch : 50),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 18, vertical: 6),
          child: DefaultTextStyle.merge(
            style: style,
            child: Row(
              mainAxisSize: inHeader ? MainAxisSize.min : MainAxisSize.max,
              mainAxisAlignment: MainAxisAlignment.center,
              spacing: 9,
              children: [
                ?before,
                Flexible(child: Text(says, textAlign: TextAlign.center)),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

/// The other way out of a page, under its [MainButton] or beside it: words alone. The space above it is the page's.
class QuietButton extends StatelessWidget {
  const QuietButton(
    this.says, {
    required this.onPress,
    this.off = false,
    this.inHeader = false,
    this.label,
    this.focusNode,
    super.key,
  });

  final String says;
  final VoidCallback onPress;

  /// A press does nothing.
  final bool off;

  /// At the end of the header of a page, and as wide as its words.
  final bool inHeader;
  final String? label;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) => Press(
    onPress: off ? () {} : onPress,
    dim: off,
    label: label,
    focusNode: focusNode,
    focusOutside: !inHeader,
    child: QuietFace(says, inHeader: inHeader),
  );
}

/// The look of a [QuietButton], for a press of another kind.
class QuietFace extends StatelessWidget {
  const QuietFace(this.says, {this.inHeader = false, super.key});
  final String says;
  final bool inHeader;

  @override
  Widget build(BuildContext context) => ConstrainedBox(
    constraints: const BoxConstraints(minHeight: Sizes.touch),
    child: Padding(
      padding: EdgeInsets.symmetric(horizontal: inHeader ? 10 : 0),
      child: Center(
        widthFactor: inHeader ? 1 : null,
        heightFactor: 1,
        child: Text(
          says,
          textAlign: TextAlign.center,
          style: TextStyles.strong.copyWith(color: context.fold.color.text),
        ),
      ),
    ),
  );
}

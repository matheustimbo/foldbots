import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'press.dart';
import 'shared_width.dart';

/// A button that answers or acts, on a card, in a letter or at the foot of a page. What cannot be taken back is a
/// `Confirm`, which has the same look.
class AnswerButton extends StatelessWidget {
  const AnswerButton(
    this.says, {
    required this.onPress,
    this.under,
    this.strong = false,
    this.disabled = false,
    this.label,
    this.focusNode,
    super.key,
  });

  final String says;
  final VoidCallback onPress;

  /// Said smaller, in the line below.
  final String? under;

  /// The one the page is for.
  final bool strong;

  /// Not to be chosen yet, and still to be read.
  final bool disabled;
  final String? label;
  final FocusNode? focusNode;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final color = disabled ? null : (strong ? talk.strongText : talk.answerText);
    final face = AnswerFace(
      strong: strong,
      disabled: disabled,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(
            says,
            style: AnswerFace.text.copyWith(color: color),
            textAlign: TextAlign.center,
          ),
          if (under case final under?)
            Text(
              under,
              style: TextStyles.note.copyWith(color: color),
              textAlign: TextAlign.center,
            ),
        ],
      ),
    );
    if (disabled) return DisabledAnswer(label: label, child: face);
    return Press(onPress: onPress, label: label, focusNode: focusNode, radius: AnswerFace.radius, child: face);
  }
}

/// The ground of an answer, with room for a finger.
class AnswerFace extends StatelessWidget {
  const AnswerFace({required this.child, this.strong = false, this.disabled = false, this.ring, super.key});

  static const radius = BorderRadius.all(Radius.circular(Sizes.answerRadius));
  static const text = TextStyles.strong;

  final Widget child;
  final bool strong;
  final bool disabled;

  /// A line around it, in this colour.
  final Color? ring;

  @override
  Widget build(BuildContext context) {
    final talk = context.talk;
    final line = disabled ? talk.border : ring;
    return DecoratedBox(
      decoration: BoxDecoration(
        color: disabled ? null : (strong ? talk.strong : talk.answer),
        borderRadius: radius,
        border: line == null ? null : Border.all(color: line, width: Sizes.border),
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(minHeight: Sizes.answer),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 8),
          child: Center(widthFactor: 1, heightFactor: 1, child: child),
        ),
      ),
    );
  }
}

/// A button that does nothing, and that a screen reader says is off.
class DisabledAnswer extends StatelessWidget {
  const DisabledAnswer({required this.child, this.label, super.key});
  final Widget child;
  final String? label;

  @override
  Widget build(BuildContext context) => Semantics(
    container: true,
    button: true,
    enabled: false,
    label: label,
    excludeSemantics: label != null,
    child: child,
  );
}

/// Answers weigh the same: they share the width, and go to the next line where they do not fit.
class Answers extends StatelessWidget {
  const Answers({required this.children, super.key});
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => SharedWidth(gap: Sizes.answerGap, children: children);
}

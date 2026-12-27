import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'glass.dart';
import 'icon.dart';
import 'press.dart';

/// A round button of glass, which floats over what scrolls. [label] is what it says aloud.
class RoundButton extends StatelessWidget {
  const RoundButton(
    this.pic, {
    required this.label,
    required this.onPress,
    this.focusNode,
    this.expanded,
    this.dim = false,
    super.key,
  });
  final Pic pic;
  final String label;
  final VoidCallback onPress;
  final FocusNode? focusNode;

  /// As of a [Press].
  final bool? expanded;
  final bool dim;

  static const _round = BorderRadius.all(Radius.circular(Sizes.touch / 2));

  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: Sizes.touch,
    child: Glass(
      radius: _round,
      child: Press(
        onPress: onPress,
        label: label,
        focusNode: focusNode,
        expanded: expanded,
        dim: dim,
        radius: _round,
        hoverColor: context.fold.color.wash,
        child: Center(
          child: PicIcon(pic, size: 21, stroke: 1.75, color: dim ? context.fold.color.faint : context.fold.color.text),
        ),
      ),
    ),
  );
}

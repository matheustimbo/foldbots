import 'package:flutter/widgets.dart';

import 'icon.dart';
import 'round_button.dart';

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

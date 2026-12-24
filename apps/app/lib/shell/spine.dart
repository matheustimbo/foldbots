import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../ui/notice.dart';
import 'above_keyboard.dart';
import 'layout.dart';

/// The frame of what stands where the list does: the list itself and the settings. The bar at the top,
/// what the app has to say under it, and [child] in the room that the places leave.
class Spine extends StatelessWidget {
  const Spine({required this.top, required this.child, this.strip, super.key});

  /// What is in the bar, from one end to the other.
  final Widget top;

  /// Between the bar and [child], under what the app says of the connection.
  final Widget? strip;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final safe = MediaQuery.paddingOf(context);
    final aside = context.shellWidth.placesAside;
    return ColoredBox(
      color: color.listBackground,
      child: LayoutBuilder(
        builder: (context, box) => Column(
          children: [
            DecoratedBox(
              decoration: BoxDecoration(
                color: color.top,
                border: Border(
                  bottom: BorderSide(color: color.topBorder, width: Sizes.border),
                ),
              ),
              child: SizedBox(
                height: topBarHeight(context),
                child: Padding(
                  padding: EdgeInsets.fromLTRB(16 + safe.left, safe.top, 8, 0),
                  child: DefaultTextStyle.merge(
                    style: TextStyle(color: color.topText),
                    child: top,
                  ),
                ),
              ),
            ),
            Expanded(
              child: Padding(
                padding: aside
                    ? EdgeInsets.only(left: Sizes.menuSide + safe.left)
                    : EdgeInsets.only(left: safe.left, bottom: placesFootHeight(context, box.maxWidth)),
                // The keyboard is over the places too.
                child: AboveKeyboard(
                  spared: placesFootHeight(context, box.maxWidth),
                  child: Column(
                    children: [
                      const ConnectionBanner(),
                      ?strip,
                      Expanded(child: child),
                    ],
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

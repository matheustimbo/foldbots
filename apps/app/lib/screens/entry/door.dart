import 'dart:math';
import 'dart:ui' show SemanticsRole;

import 'package:flutter/widgets.dart';

import '../../shell/layout.dart';
import '../../shell/places.dart';
import '../../theme/theme.dart';
import '../../words/words.dart';

/// The door of the app, for a device that is not in: its mark, and one letter that says one sentence and one next step.
class DoorPage extends StatelessWidget {
  const DoorPage({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final width = context.shellWidth;
    final safe = MediaQuery.paddingOf(context);
    final over = width.placesAside ? 18.0 : 0.0;
    return Semantics(
      container: true,
      explicitChildNodes: true,
      role: SemanticsRole.main,
      child: ColoredBox(
        color: context.talk.background,
        child: Padding(
          // Over the keyboard of a phone, so that the field scrolls into what is left.
          padding: EdgeInsets.only(top: over, bottom: MediaQuery.viewInsetsOf(context).bottom),
          child: LayoutBuilder(
            builder: (context, room) => SingleChildScrollView(
              child: ConstrainedBox(
                constraints: BoxConstraints(minHeight: room.maxHeight),
                child: Align(
                  alignment: width.beside ? Alignment.center : Alignment.topCenter,
                  heightFactor: 1,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 522),
                    child: Padding(
                      padding: EdgeInsets.fromLTRB(
                        max(16, safe.left),
                        26 + safe.top,
                        max(16, safe.right),
                        24 + safe.bottom,
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        mainAxisSize: MainAxisSize.min,
                        children: [
                          Padding(
                            padding: const EdgeInsets.fromLTRB(2, 0, 2, 20),
                            child: Row(
                              spacing: 11,
                              children: [
                                const Mark(size: 40),
                                Expanded(
                                  child: Semantics(header: true, child: Text(t.entry.app, style: TextStyles.space)),
                                ),
                              ],
                            ),
                          ),
                          child,
                        ],
                      ),
                    ),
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

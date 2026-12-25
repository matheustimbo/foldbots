import 'dart:math';

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../ui/glass.dart';
import '../ui/notice.dart';
import 'above_keyboard.dart';
import 'layout.dart';

/// The frame of what stands where the list does: the list itself and the settings. Its buttons, its name and its foot
/// float over [child], which scrolls under them. [child] finds the room they take in the padding of its [MediaQuery].
class Spine extends StatelessWidget {
  const Spine({
    required this.start,
    required this.title,
    required this.child,
    this.end,
    this.strip,
    this.foot,
    super.key,
  });

  /// The buttons beside [title], each in the room of a finger.
  final Widget start;
  final Widget title;
  final Widget? end;

  /// Under the title and what the app says of the connection. It stays in sight.
  final Widget? strip;

  /// Near the thumb, from side to side.
  final Widget? foot;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color;
    final safe = MediaQuery.paddingOf(context);
    final head = headRoom(context);
    return ColoredBox(
      color: color.listBackground,
      child: AboveKeyboard(
        child: Builder(
          builder: (context) {
            // The keyboard is over the device's own bar too.
            final under = MediaQuery.paddingOf(context).bottom;
            return BackdropGroup(
              child: Stack(
                fit: StackFit.expand,
                children: [
                  LayoutBuilder(
                    builder: (context, page) => CustomMultiChildLayout(
                      delegate: _Under(head),
                      children: [
                        LayoutId(
                          id: _Part.strip,
                          child: Column(mainAxisSize: MainAxisSize.min, children: [const ConnectionBanner(), ?strip]),
                        ),
                        LayoutId(
                          id: _Part.child,
                          child: LayoutBuilder(
                            builder: (context, box) {
                              // With something to say over it, it begins under that, and not under the title.
                              final isWhole = box.maxHeight == page.maxHeight;
                              return MediaQuery(
                                data: MediaQuery.of(context).copyWith(
                                  padding: EdgeInsets.fromLTRB(
                                    safe.left,
                                    isWhole ? head : 0,
                                    0,
                                    (foot == null ? 16 : Sizes.listFoot) + under,
                                  ),
                                ),
                                child: child,
                              );
                            },
                          ),
                        ),
                      ],
                    ),
                  ),
                  Positioned(
                    left: 0,
                    right: 0,
                    top: 0,
                    height: head,
                    child: Fades.top(color: color.listBackground),
                  ),
                  Positioned(
                    left: 0,
                    right: 0,
                    top: 0,
                    child: Padding(
                      padding: EdgeInsets.fromLTRB(
                        Sizes.headSide + safe.left,
                        Sizes.headTop + safe.top,
                        Sizes.headSide,
                        0,
                      ),
                      child: Row(
                        spacing: 8,
                        children: [
                          start,
                          Expanded(
                            child: DefaultTextStyle.merge(
                              style: TextStyles.space.copyWith(color: color.topText),
                              textAlign: TextAlign.center,
                              child: title,
                            ),
                          ),
                          end ?? const SizedBox(width: Sizes.touch),
                        ],
                      ),
                    ),
                  ),
                  if (foot case final foot?) ...[
                    Positioned(
                      left: 0,
                      right: 0,
                      bottom: 0,
                      height: Sizes.listFoot + under,
                      child: Fades.foot(color: color.listBackground),
                    ),
                    Positioned(
                      left: 0,
                      right: 0,
                      bottom: 0,
                      child: Padding(padding: EdgeInsets.fromLTRB(13 + safe.left, 0, 13, 13 + under), child: foot),
                    ),
                  ],
                ],
              ),
            );
          },
        ),
      ),
    );
  }
}

enum _Part { strip, child }

class _Under extends MultiChildLayoutDelegate {
  _Under(this.head);
  final double head;

  @override
  void performLayout(Size size) {
    final strip = layoutChild(_Part.strip, BoxConstraints(maxWidth: size.width, maxHeight: size.height));
    positionChild(_Part.strip, Offset(0, head));
    final top = strip.height == 0 ? 0.0 : head + strip.height;
    layoutChild(_Part.child, BoxConstraints.tightFor(width: size.width, height: max(0, size.height - top)));
    positionChild(_Part.child, Offset(0, top));
  }

  @override
  bool shouldRelayout(_Under old) => old.head != head;
}

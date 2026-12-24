import 'package:flutter/foundation.dart';
import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import '../words/words.dart';

/// Lets the owner select the text that is under it, over many messages at once, and copy it: with a mouse and the
/// computer's own keys, or held with a finger, and then two handles and a button.
///
/// One goes around a whole conversation. A text that is not to go along is in a `SelectionContainer.disabled`.
class SelectableWords extends StatelessWidget {
  const SelectableWords({required this.child, super.key});
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final color = context.fold.color.focus;
    return DefaultSelectionStyle(
      selectionColor: color.withValues(alpha: 0.35),
      child: SelectableRegion(
        selectionControls: switch (defaultTargetPlatform) {
          TargetPlatform.android || TargetPlatform.iOS => SelectionHandles(color),
          _ => emptyTextSelectionControls,
        },
        contextMenuBuilder: _menu,
        child: child,
      ),
    );
  }

  static Widget _menu(BuildContext context, SelectableRegionState region) => _Menu(
    items: region.contextMenuButtonItems.where((item) => item.type == ContextMenuButtonType.copy).toList(),
    anchors: region.contextMenuAnchors,
  );
}

/// What a field offers for its text, held with a finger or pressed with the other button of a mouse.
Widget fieldMenu(BuildContext context, EditableTextState field) {
  if (SystemContextMenu.isSupportedByField(field)) return SystemContextMenu.editableText(editableTextState: field);
  const offered = {
    ContextMenuButtonType.cut,
    ContextMenuButtonType.copy,
    ContextMenuButtonType.paste,
    ContextMenuButtonType.selectAll,
  };
  return _Menu(
    items: field.contextMenuButtonItems.where((item) => offered.contains(item.type)).toList(),
    anchors: field.contextMenuAnchors,
  );
}

class _Menu extends StatelessWidget {
  const _Menu({required this.items, required this.anchors});
  final List<ContextMenuButtonItem> items;
  final TextSelectionToolbarAnchors anchors;

  /// The app has words of its own only for the copy. The others are Flutter's.
  static String _says(BuildContext context, ContextMenuButtonType type) {
    final words = WidgetsLocalizations.of(context);
    return switch (type) {
      ContextMenuButtonType.cut => words.cutButtonLabel,
      ContextMenuButtonType.paste => words.pasteButtonLabel,
      ContextMenuButtonType.selectAll => words.selectAllButtonLabel,
      _ => t.copy.copy,
    };
  }

  @override
  Widget build(BuildContext context) {
    if (items.isEmpty) return const SizedBox.shrink();
    final color = context.fold.color;
    final around = MediaQuery.paddingOf(context) + const EdgeInsets.all(8);
    return Padding(
      padding: around,
      child: CustomSingleChildLayout(
        delegate: _BesideSelection(anchors, around.topLeft),
        child: DecoratedBox(
          decoration: BoxDecoration(color: color.toast, borderRadius: const BorderRadius.all(Radius.circular(12))),
          child: Wrap(
            children: [
              for (final item in items)
                // Not a `Press`: the focus that it takes would end the selection.
                Semantics(
                  button: true,
                  child: GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: item.onPressed,
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(minWidth: 86, minHeight: Sizes.touch),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 8),
                        child: Center(
                          widthFactor: 1,
                          heightFactor: 1,
                          child: Text(
                            _says(context, item.type),
                            style: TextStyles.hintStrong.copyWith(color: color.toastText),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Above what is selected, or under it when there is no room.
class _BesideSelection extends SingleChildLayoutDelegate {
  _BesideSelection(this.anchors, this.origin);
  final TextSelectionToolbarAnchors anchors;

  /// Where the place it is laid out in starts, on the screen.
  final Offset origin;

  /// The handles are under the selection.
  static const _handle = 26.0;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) => constraints.loosen();

  @override
  Offset getPositionForChild(Size size, Size childSize) {
    final above = anchors.primaryAnchor - origin;
    final under = (anchors.secondaryAnchor ?? anchors.primaryAnchor) - origin;
    final fits = above.dy - childSize.height - 8 >= 0;
    final y = fits ? above.dy - childSize.height - 8 : under.dy + _handle;
    return Offset(
      (above.dx - childSize.width / 2).clamp(0, size.width - childSize.width),
      y.clamp(0, size.height - childSize.height),
    );
  }

  @override
  bool shouldRelayout(_BesideSelection old) => old.anchors != anchors || old.origin != origin;
}

/// The two ends of a selection: a bar beside the letters, and a round end to hold.
class SelectionHandles extends TextSelectionControls with TextSelectionHandleControls {
  SelectionHandles(this.color);
  final Color color;

  static const _radius = 7.0;

  @override
  Size getHandleSize(double textLineHeight) => Size(_radius * 2, textLineHeight + _radius * 2);

  /// The round end is over the first letter, and under the last one.
  @override
  Offset getHandleAnchor(TextSelectionHandleType type, double textLineHeight) => switch (type) {
    TextSelectionHandleType.left => Offset(_radius, textLineHeight + _radius * 2),
    _ => Offset(_radius, textLineHeight),
  };

  @override
  Widget buildHandle(
    BuildContext context,
    TextSelectionHandleType type,
    double textLineHeight, [
    VoidCallback? onTap,
  ]) => SizedBox.fromSize(
    size: getHandleSize(textLineHeight),
    child: type == TextSelectionHandleType.collapsed
        ? null
        : CustomPaint(painter: _HandlePainter(color, up: type == TextSelectionHandleType.left)),
  );
}

class _HandlePainter extends CustomPainter {
  const _HandlePainter(this.color, {required this.up});
  final Color color;
  final bool up;

  @override
  void paint(Canvas canvas, Size size) {
    const radius = SelectionHandles._radius;
    final paint = Paint()..color = color;
    canvas
      ..drawCircle(Offset(radius, up ? radius : size.height - radius), radius, paint)
      ..drawRect(
        Rect.fromLTRB(radius - 1, up ? radius : 0, radius + 1, up ? size.height : size.height - radius),
        paint,
      );
  }

  @override
  bool shouldRepaint(_HandlePainter old) => old.color != color || old.up != up;
}

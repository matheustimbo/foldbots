import 'package:flutter/widgets.dart';

/// Brings [context]'s box into what scrolls around it, with [margin] of room, as little as it takes.
void bringIntoView(BuildContext context, {EdgeInsets margin = EdgeInsets.zero}) =>
    WidgetsBinding.instance.addPostFrameCallback((_) {
      final box = context.mounted ? context.findRenderObject() : null;
      if (box is RenderBox && box.hasSize) box.showOnScreen(rect: margin.inflateRect(Offset.zero & box.size));
    });

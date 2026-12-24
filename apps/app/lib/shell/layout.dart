import 'dart:math';

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';

/// The layouts by the width of the window, as the React app has them. A phone shows the home, the
/// settings or one page over them. From 600 the list and what it opens stand side by side, from 840 the
/// places go to the side, and from 1200 a third column says who the owner talks to.
enum ShellWidth {
  phone(0),
  halves(600),
  side(840),
  three(1200);

  const ShellWidth(this.from);
  final double from;

  static ShellWidth of(double width) => values.lastWhere((each) => width >= each.from);

  /// What the list opens stands beside it, and does not take its place.
  bool get beside => this != phone;

  /// The places are down the side, and not at the foot.
  bool get placesAside => index >= side.index;
}

extension LayoutOfContext on BuildContext {
  ShellWidth get shellWidth => ShellWidth.of(MediaQuery.widthOf(this));
}

/// Little room for the text in [width], as in a large font: what stands beside a text goes under it.
/// The React app asks for 18rem, and a letter twice as large makes a rem twice as long.
bool isNarrow(BuildContext context, double width) => width < 18 * MediaQuery.textScalerOf(context).scale(16);

/// The height of the bar over the list, with the part under the device's own bar.
double topBarHeight(BuildContext context) {
  final bar = context.shellWidth.beside ? Sizes.topBarWide : Sizes.topBar;
  final name = MediaQuery.textScalerOf(context).scale(TextStyles.space.fontSize!) * TextStyles.space.height!;
  return max(bar, name + 4) + MediaQuery.paddingOf(context).top;
}

/// The room of the places at the foot, with the part under the device's own bar. None when they are at
/// the side.
double placesFootHeight(BuildContext context, double width) {
  if (context.shellWidth.placesAside) return 0;
  return max(Sizes.menu, placeHeight(context, isNarrow(context, width))) + MediaQuery.paddingOf(context).bottom;
}

/// The height of one place at the foot: its picture and, with room for it, its name.
double placeHeight(BuildContext context, bool narrow) => narrow
    ? 8 + Sizes.menuIcon + 8
    : 8 +
          Sizes.menuIcon +
          3 +
          MediaQuery.textScalerOf(context).scale(TextStyles.place.fontSize!) * TextStyles.place.height! +
          3;

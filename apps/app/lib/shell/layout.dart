import 'dart:math';

import 'package:flutter/widgets.dart';

import '../theme/theme.dart';
import 'rail.dart';

/// The layouts by the width of the window, as the React app has them. A phone shows the home, the
/// settings or one page over them. From 600 the list and what it opens stand side by side, from 840 the
/// list is the narrow one of the two, and from 1200 a third column says who the owner talks to.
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

  /// What the list opens has the most of the window.
  bool get placesAside => index >= side.index;
}

/// The bar of the places. A window that is narrower than [from] has a drawer instead.
abstract final class Rail {
  static const double from = 744;

  /// From here on there is room for the names too.
  static const double opensFrom = 840;
  static const double narrow = 68;
  static const double wide = 212;
}

extension LayoutOfContext on BuildContext {
  /// The names in the bar take their room from the others, as a narrower window would.
  ShellWidth get shellWidth => ShellWidth.of(MediaQuery.widthOf(this) - _railNames);

  double get railWidth => Rail.narrow + _railNames;
  double get _railNames =>
      railIsWide ? (Rail.wide - Rail.narrow) * (MediaQuery.textScalerOf(this).scale(16) / 16).clamp(1, 1.6) : 0;

  bool get hasRail => MediaQuery.widthOf(this) >= Rail.from;
  bool get railOpens => MediaQuery.widthOf(this) >= Rail.opensFrom;
  bool get railIsWide => railOpens && (RailScope.maybeOf(this)?.isWide ?? false);
}

/// Little room for the text in [width], as in a large font: what stands beside a text goes under it.
/// The React app asks for 18rem, and a letter twice as large makes a rem twice as long.
bool isNarrow(BuildContext context, double width) => width < 18 * MediaQuery.textScalerOf(context).scale(16);

/// How wide the list is, where it and what it opens have [width] together.
double listWidth(ShellWidth layout, double width) => switch (layout) {
  ShellWidth.phone => width,
  // Two equal halves, with nothing across the fold of the device between them.
  ShellWidth.halves => width / 2,
  _ => (width * 0.32).clamp(Sizes.listLeast, Sizes.list),
};

/// Where what scrolls begins, under the buttons and the name that float over it, with the part under the device's own bar.
double headRoom(BuildContext context) {
  final name = MediaQuery.textScalerOf(context).scale(TextStyles.space.fontSize!) * TextStyles.space.height!;
  return Sizes.listTop + max(0, name - Sizes.touch) + MediaQuery.paddingOf(context).top;
}

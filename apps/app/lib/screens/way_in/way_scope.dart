import 'package:flutter/widgets.dart';

import '../../platform/service_native.dart';

/// Gives the door the way in by a link. A test of the door alone has none.
class WayScope extends InheritedWidget {
  const WayScope({
    required this.use,
    required this.wasIn,
    required this.typed,
    required super.child,
    this.askForLink,
    this.canGoBack,
    this.goBack,
    this.isUnanswered,
    super.key,
  });
  final void Function(PairingLink link) use;

  /// The app keeps the address of a service that let it in.
  final bool wasIn;

  final TypedLink typed;

  /// Opens the place of a link, for a device that was in.
  final VoidCallback? askForLink;

  /// Whether there is a service of before, which [goBack] opens again. It ends as the link lets the device in.
  final bool Function()? canGoBack;
  final VoidCallback? goBack;

  /// The service did not answer once, and gave no space yet.
  final bool Function()? isUnanswered;

  static WayScope? maybeOf(BuildContext context) => context.getInheritedWidgetOfExactType<WayScope>();

  @override
  bool updateShouldNotify(WayScope old) => false;
}

import 'package:flutter/widgets.dart';

import '../../platform/service_native.dart';

/// Gives the door the way in by a link. A test of the door alone has none.
class WayScope extends InheritedWidget {
  const WayScope({required this.use, required this.wasIn, required this.typed, required super.child, super.key});
  final void Function(PairingLink link) use;

  /// The app keeps the address of a service that let it in.
  final bool wasIn;

  final TypedLink typed;

  static WayScope? maybeOf(BuildContext context) => context.getInheritedWidgetOfExactType<WayScope>();

  @override
  bool updateShouldNotify(WayScope old) => false;
}

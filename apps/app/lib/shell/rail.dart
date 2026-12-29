import 'package:flutter/widgets.dart';

import '../platform/device.dart';

/// The bar of the places, beside the list where there is room for it: their icons, and their names when the owner wants
/// them. This device keeps which.
final class RailStore extends ChangeNotifier {
  RailStore(this._device);
  static const _key = 'foldbots.rail';
  final ThisDevice _device;

  bool get isWide => _device.read(_key) == 'wide';

  void toggle() {
    _device.keep(_key, isWide ? 'narrow' : 'wide');
    notifyListeners();
  }
}

class RailScope extends InheritedNotifier<RailStore> {
  const RailScope({required RailStore store, required super.child, super.key}) : super(notifier: store);

  static RailStore? maybeOf(BuildContext context) => context.dependOnInheritedWidgetOfExactType<RailScope>()?.notifier;
}

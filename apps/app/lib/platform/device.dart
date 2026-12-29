import 'package:flutter/widgets.dart';

import '../theme/tokens.g.dart';

/// What the app asks of the platform it runs on, beside the screen: a few small things kept on the
/// device, and how the window looks around the app. Nothing secret goes here: the device's credential
/// goes where the client's own store puts it.
abstract interface class ThisDevice {
  /// What was kept under [key], or null. In memory by the time the app starts: the first frame has the
  /// owner's theme.
  String? read(String key);

  /// What is kept under [key] and would still be there for a page that is loaded again. [read] also gives what a browser
  /// refused to store, which goes with the page. Elsewhere it is what another copy of the app may have written, and it
  /// throws when that cannot be read now.
  String? stored(String key);

  /// A device that keeps nothing still has it until the app closes.
  void keep(String key, String value);

  /// [ifIs]: only while that is what is kept, which another copy of the app may have changed since this one read it.
  void forget(String key, {String? ifIs});

  /// For a page that is loaded again, which finds it there. This tab alone has it, and only until it closes. What has no
  /// pages keeps none.
  void note(String key, String value);

  /// What was noted, once: it is gone then.
  String? takeNote(String key);

  /// Ends when what was kept until now would still be there after the app closed.
  Future<void> get written;

  /// Whether a browser asks the owner before it loads the page again, closes it or leaves it: something lives in the
  /// page alone. Elsewhere it does nothing.
  void holdLeaving(bool holds);

  /// Calls [changed] when another tab of the browser kept something.
  void onKeptElsewhere(void Function() changed);

  /// Tells what is around the app, such as the browser's bar, the theme on screen.
  void showTheme(FoldTheme theme);

  /// Opens a page of the web outside of the app, which it knows nothing of. [address] is one that `webAddress` gave.
  void open(String address);

  /// Opens the place where the owner gets a newer version of the app itself. False when it did not open. Null where the app
  /// comes from no such place, as a page does, which comes with the service.
  Future<bool> Function()? get openStore;

  /// Runs the app anew, for a build the service no longer speaks to. Null where that is not possible.
  void Function()? get reload;

  static const _arrived = 'foldbots.updated';

  /// Loads the page again. Only one that [isNew], of another version than this one, says so once it is back.
  static void loadPage(ThisDevice device, {required bool isNew}) {
    if (isNew) device.note(_arrived, '1');
    device.reload?.call();
  }

  /// Whether this page came by [loadPage] as a new one. It says so once.
  static bool takeArrival(ThisDevice device) => device.takeNote(_arrived) != null;

  static ThisDevice of(BuildContext context) => context.getInheritedWidgetOfExactType<DeviceScope>()!.device;
}

class DeviceScope extends InheritedWidget {
  const DeviceScope({required this.device, required super.child, super.key});
  final ThisDevice device;

  @override
  bool updateShouldNotify(DeviceScope old) => old.device != device;
}

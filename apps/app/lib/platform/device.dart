import '../theme/tokens.g.dart';

/// What the app asks of the platform it runs on, beside the screen: a few small things kept on the
/// device, and how the window looks around the app. Nothing secret goes here: the device's credential
/// goes where the client's own store puts it.
abstract interface class Device {
  /// What was kept under [key], or null. In memory by the time the app starts: the first frame has the
  /// owner's theme.
  String? read(String key);

  /// A device that keeps nothing still has it until the app closes.
  void keep(String key, String value);

  /// Calls [changed] when another tab of the browser kept something.
  void onKeptElsewhere(void Function() changed);

  /// Tells what is around the app, such as the browser's bar, the theme on screen.
  void showTheme(FoldTheme theme);

  /// Runs the app anew, for a build the service no longer speaks to. Null where that is not possible.
  void Function()? get reload;
}

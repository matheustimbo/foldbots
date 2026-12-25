import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';

import '../platform/device.dart';
import 'tokens.g.dart';

export 'motion.dart';
export 'tokens.g.dart';

/// `device`: light or dark as the device is.
enum ThemeChoice {
  dark,
  blue,
  light,
  device;

  FoldTheme? get fixed => switch (this) {
    dark => FoldTheme.dark,
    blue => FoldTheme.blue,
    light => FoldTheme.light,
    device => null,
  };
}

/// The app's theme. It follows the device between light and dark until the owner fixes one of the
/// three, and the owner chooses which dark it uses at night. Both choices stay on this device, under the
/// names the React app gives them, so that a browser with a choice made there keeps it here.
final class ThemeStore extends ChangeNotifier with WidgetsBindingObserver {
  ThemeStore(this._device) : _light = _lightNow() {
    WidgetsBinding.instance.addObserver(this);
    _device.onKeptElsewhere(_changed);
    _device.showTheme(now);
  }

  static const _themeKey = 'foldbots.theme';
  static const _darkKey = 'foldbots.dark';

  final ThisDevice _device;
  bool _light;

  static bool _lightNow() => WidgetsBinding.instance.platformDispatcher.platformBrightness == Brightness.light;

  ThemeChoice get choice => ThemeChoice.values.asNameMap()[_device.read(_themeKey)] ?? ThemeChoice.device;

  /// The dark the app uses while it follows the device: [ThemeChoice.dark] or [ThemeChoice.blue].
  ThemeChoice get darkChoice => _device.read(_darkKey) == ThemeChoice.blue.name ? ThemeChoice.blue : ThemeChoice.dark;

  /// The theme on screen.
  FoldTheme get now => choice.fixed ?? (_light ? FoldTheme.light : darkChoice.fixed!);

  /// A dark that is fixed is also the one to come back to when the app follows the device again.
  void choose(ThemeChoice choice) {
    _device.keep(_themeKey, choice.name);
    if (choice == ThemeChoice.dark || choice == ThemeChoice.blue) _device.keep(_darkKey, choice.name);
    _changed();
  }

  void chooseDark(ThemeChoice dark) {
    _device.keep(_darkKey, dark.name);
    _changed();
  }

  @override
  void didChangePlatformBrightness() {
    _light = _lightNow();
    _changed();
  }

  void _changed() {
    _device.showTheme(now);
    notifyListeners();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }
}

/// The colours of the theme on screen, for what is under it: `context.fold.color.text`.
class Themed extends StatelessWidget {
  const Themed({required this.store, required this.child, super.key});
  final ThemeStore store;
  final Widget child;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: store,
    child: child,
    builder: (context, child) {
      final theme = store.now;
      final lightTop = theme.color.top.computeLuminance() > 0.4;
      return AnnotatedRegion(
        value: (lightTop ? SystemUiOverlayStyle.dark : SystemUiOverlayStyle.light).copyWith(
          statusBarColor: const Color(0x00000000),
          systemNavigationBarColor: theme.color.menuBottom,
        ),
        child: _FoldThemeScope(
          theme: theme,
          store: store,
          child: DefaultTextStyle(
            style: TextStyles.body.copyWith(color: theme.color.text),
            child: child!,
          ),
        ),
      );
    },
  );
}

class _FoldThemeScope extends InheritedWidget {
  const _FoldThemeScope({required this.theme, required this.store, required super.child});
  final FoldTheme theme;
  final ThemeStore store;

  @override
  bool updateShouldNotify(_FoldThemeScope old) => old.theme != theme || old.store != store;
}

extension ThemeOfContext on BuildContext {
  FoldTheme get fold => dependOnInheritedWidgetOfExactType<_FoldThemeScope>()!.theme;

  /// For the page that chooses the theme.
  ThemeStore get themes => dependOnInheritedWidgetOfExactType<_FoldThemeScope>()!.store;

  /// The colours of the conversation this is in: those of a bot under a [TalkGround], and of a page elsewhere.
  TalkColors get talk => fold.talk(dependOnInheritedWidgetOfExactType<TalkGround>()?.paint ?? BotPaint.channel);

  /// What a page about a bot marks in its colour: an icon, the field with the focus. On a light ground none of those
  /// can be read, and it is the app's own.
  Color get tint => fold == FoldTheme.light ? fold.color.brand : talk.action;
}

/// What is under it has the colours of a conversation in [paint].
class TalkGround extends InheritedWidget {
  const TalkGround({required this.paint, required super.child, super.key});
  final BotPaint paint;

  @override
  bool updateShouldNotify(TalkGround old) => old.paint != paint;
}

import 'dart:async';
import 'dart:ui' show AppExitResponse, AppExitType, ViewFocusEvent, ViewFocusState;

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import 'platform/device.dart';
import 'routes/history.dart';
import 'routes/router.dart';
import 'screens/entry/entry_screen.dart';
import 'shell/rail.dart';
import 'shell/shell.dart';
import 'store/select.dart';
import 'theme/theme.dart';
import 'ui/keyboard.dart';
import 'ui/ring.dart';
import 'ui/toast.dart';
import 'words/words.dart';

/// The whole app, on what it is given: a client, the steps that the device's back undoes, and the
/// device. A test gives it its own.
class FoldBotsApp extends StatefulWidget {
  const FoldBotsApp({required this.client, required this.history, required this.device, super.key});
  final FoldClient client;
  final PageHistory history;
  final ThisDevice device;

  @override
  State<FoldBotsApp> createState() => _FoldBotsAppState();
}

class _FoldBotsAppState extends State<FoldBotsApp> with WidgetsBindingObserver {
  late final _router = AppRouter(widget.history);
  late final _themes = ThemeStore(widget.device);
  late final _rail = RailStore(widget.device);
  final _toaster = Toaster();
  late final Cancel _stopListening;
  bool _isOut = false;

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _stopListening = widget.client.listen(_leaveWhenOut);
    _leaveWhenOut();
  }

  /// A device that is out shows nothing of the space from that frame on: not in passing, nor in the address.
  void _leaveWhenOut() {
    final wasOut = _isOut;
    _isOut = widget.client.state.entry is EntryBarred;
    if (!_isOut || wasOut) return;
    _toaster.hush();
    _router.leaveAll();
  }

  /// A page gives the focus to its first sentence. In a browser that brings the focus into the app, and Flutter answers
  /// that by giving it to the first control: what has it already keeps it. Who comes in by Tab finds nothing with the
  /// focus, and begins at the first control.
  @override
  void didChangeViewFocus(ViewFocusEvent event) {
    final now = FocusManager.instance.primaryFocus;
    if (event.state == ViewFocusState.focused && now is! FocusScopeNode) now?.requestFocus();
  }

  /// Closing the window of a computer waits for what was just kept, and for the owner when a page would lose something.
  @override
  Future<AppExitResponse> didRequestAppExit() async {
    await widget.device.written;
    final closes = ServicesBinding.instance.exitApplication;
    if (_router.holds(null, () => unawaited(closes(AppExitType.required)))) return AppExitResponse.cancel;
    return AppExitResponse.exit;
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _stopListening();
    _router.dispose();
    _themes.dispose();
    _rail.dispose();
    _toaster.dispose();
    super.dispose();
  }

  // No navigator: the router says what is on screen, and the shell puts it there.
  @override
  Widget build(BuildContext context) => WidgetsApp(
    title: t.entry.app,
    color: _themes.now.color.top,
    locale: const Locale('pt', 'BR'),
    supportedLocales: const [Locale('pt', 'BR')],
    localizationsDelegates: const [DefaultWidgetsLocalizations.delegate],
    debugShowCheckedModeBanner: false,
    builder: (context, _) => Themed(
      store: _themes,
      child: RingScope(
        child: ClientScope(
          client: widget.client,
          child: DeviceScope(
            device: widget.device,
            child: RouterScope(
              router: _router,
              child: ToastLayer(
                toaster: _toaster,
                child: ScrollConfiguration(
                  behavior: const AppScrolls(),
                  child: TapClosesKeyboard(
                    child: Overlay.wrap(
                      child: Select(
                        // What the door still has to say of a link stays until the owner goes on, with the space there too.
                        (state) => state.space != null && (state.entry == null || state.entry is EntryPaired),
                        builder: (context, isIn, _) =>
                            isIn ? RailScope(store: _rail, child: const Shell()) : const EntryScreen(),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

/// One sentence, while there is no client to show anything of.
class Splash extends StatefulWidget {
  const Splash(this.text, {required this.device, super.key});
  final String text;
  final ThisDevice device;

  @override
  State<Splash> createState() => _SplashState();
}

class _SplashState extends State<Splash> {
  late final _themes = ThemeStore(widget.device);

  @override
  void dispose() {
    _themes.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => WidgetsApp(
    title: t.entry.app,
    color: _themes.now.color.top,
    debugShowCheckedModeBanner: false,
    builder: (context, _) => Themed(store: _themes, child: SplashText(widget.text)),
  );
}

/// As the React app: no bar beside what scrolls, and nothing drawn past its end.
class AppScrolls extends ScrollBehavior {
  const AppScrolls();

  @override
  Widget buildScrollbar(BuildContext context, Widget child, ScrollableDetails details) => child;
  @override
  Widget buildOverscrollIndicator(BuildContext context, Widget child, ScrollableDetails details) => child;
}

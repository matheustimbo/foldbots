import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../app.dart';
import '../../platform/device.dart';
import '../../platform/safe/safe_place.dart';
import '../../platform/service_native.dart';
import '../../routes/history.dart';
import '../../theme/theme.dart';
import '../../ui/ring.dart';
import '../../ui/toast.dart';
import '../../words/words.dart';
import '../entry/door.dart';
import '../entry/refused.dart';
import 'letters.dart';
import 'link_letter.dart';
import 'way_scope.dart';

/// The app where no page gives the address of the service: the door that takes a link, and then the app itself.
class NativeApp extends StatelessWidget {
  const NativeApp({required this.way, required this.device, required this.history, super.key});
  final WayIn way;
  final ThisDevice device;
  final PageHistory Function() history;

  void _use(PairingLink link) => unawaited(way.use(link));
  void _tryAgain() => unawaited(way.tryAgain());
  void _goBack() => unawaited(way.goBack());

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: way,
    builder: (context, _) => switch (way.now) {
      WayOpening() => Splash(t.app.connecting, device: device),
      WayAsking(:final keeps) => _door([
        const Refused(EntryBarred(BarredByService(EntryRefusalKnown.notPaired), lostText: false, others: null)),
        if (!keeps) NoPlaceLetter(isLinux: _isLinux),
        LinkLetter(onUse: _use, typed: way.typed),
      ]),
      WayShut(trouble: SafeTrouble.shut) => _door([
        ShutLetter(onTryAgain: _tryAgain),
      ], onBack: way.canGoBack ? _goBack : null),
      WayShut(trouble: SafeTrouble.noPlace) => _door([
        NoPlaceLetter(isLinux: _isLinux, onTryAgain: _tryAgain),
        LinkLetter(onUse: _use, typed: way.typed),
      ], onBack: way.canGoBack ? _goBack : null),
      WayOpen(mustSay: true) => _door([NoPlaceLetter(isLinux: _isLinux, onGoOn: way.said)]),
      // Over the app, and not in it: a connection that comes back does not take the field away.
      WayOpen() when way.asksForLink => _door([LinkLetter(onUse: _use, typed: way.typed)], onBack: way.leaveLink),
      WayOpen(:final client) => WayScope(
        key: ObjectKey(client),
        use: _use,
        typed: way.typed,
        askForLink: way.askForLink,
        canGoBack: () => way.canGoBack,
        goBack: _goBack,
        isUnanswered: () => way.isUnanswered,
        wasIn: device.read(WayIn.serviceKey) == client.origin,
        child: FoldBotsApp(client: client, history: history(), device: device),
      ),
    },
  );

  bool get _isLinux => defaultTargetPlatform == TargetPlatform.linux;

  Widget _door(List<Widget> letters, {VoidCallback? onBack}) => _Door(
    device: device,
    onBack: onBack,
    child: Letters([...letters, if (onBack != null) UnderLetters.back(onPress: onBack)]),
  );
}

/// The door while there is no client, with what the app puts around its own.
class _Door extends StatefulWidget {
  const _Door({required this.device, required this.child, this.onBack});
  final ThisDevice device;

  /// What Escape and the device's back do. Null: nothing is behind this page.
  final VoidCallback? onBack;
  final Widget child;

  @override
  State<_Door> createState() => _DoorState();
}

class _DoorState extends State<_Door> with WidgetsBindingObserver {
  late final _themes = ThemeStore(widget.device);
  final _toaster = Toaster();

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _tellSystem(widget.onBack != null);
  }

  @override
  void didUpdateWidget(_Door old) {
    super.didUpdateWidget(old);
    _tellSystem(widget.onBack != null);
  }

  /// Android asks before it shows the app going away under the finger.
  void _tellSystem(bool hasBack) => unawaited(SystemNavigator.setFrameworkHandlesBack(hasBack));

  @override
  Future<bool> didPopRoute() async {
    final onBack = widget.onBack;
    onBack?.call();
    return onBack != null;
  }

  KeyEventResult _key(FocusNode _, KeyEvent event) {
    final onBack = widget.onBack;
    if (onBack == null || event.logicalKey != LogicalKeyboardKey.escape) return KeyEventResult.ignored;
    if (event is KeyDownEvent) onBack();
    return KeyEventResult.handled;
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    if (widget.onBack != null) _tellSystem(false);
    _themes.dispose();
    _toaster.dispose();
    super.dispose();
  }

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
        child: DeviceScope(
          device: widget.device,
          child: ToastLayer(
            toaster: _toaster,
            child: ScrollConfiguration(
              behavior: const AppScrolls(),
              child: Overlay.wrap(
                child: Focus(
                  autofocus: true,
                  skipTraversal: true,
                  onKeyEvent: _key,
                  child: DoorPage(child: widget.child),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

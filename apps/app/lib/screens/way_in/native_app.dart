import 'dart:async';

import 'package:flutter/foundation.dart';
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
      WayShut(trouble: SafeTrouble.shut) => _door([ShutLetter(onTryAgain: _tryAgain)]),
      WayShut(trouble: SafeTrouble.noPlace) => _door([
        NoPlaceLetter(isLinux: _isLinux, onTryAgain: _tryAgain),
        LinkLetter(onUse: _use, typed: way.typed),
      ]),
      WayOpen(mustSay: true) => _door([NoPlaceLetter(isLinux: _isLinux, onGoOn: way.said)]),
      WayOpen(:final client) => WayScope(
        key: ObjectKey(client),
        use: _use,
        typed: way.typed,
        wasIn: device.read(WayIn.serviceKey) == client.origin,
        child: FoldBotsApp(client: client, history: history(), device: device),
      ),
    },
  );

  bool get _isLinux => defaultTargetPlatform == TargetPlatform.linux;

  Widget _door(List<Widget> letters) => _Door(device: device, child: Letters(letters));
}

/// The door while there is no client, with what the app puts around its own.
class _Door extends StatefulWidget {
  const _Door({required this.device, required this.child});
  final ThisDevice device;
  final Widget child;

  @override
  State<_Door> createState() => _DoorState();
}

class _DoorState extends State<_Door> {
  late final _themes = ThemeStore(widget.device);
  final _toaster = Toaster();

  @override
  void dispose() {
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
              child: Overlay.wrap(child: DoorPage(child: widget.child)),
            ),
          ),
        ),
      ),
    ),
  );
}

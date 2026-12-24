import 'package:flutter/widgets.dart';

import 'platform/device.dart';
import 'routes/history.dart';
import 'routes/router.dart';
import 'screens/entry/entry_screen.dart';
import 'shell/shell.dart';
import 'store/client.dart';
import 'store/select.dart';
import 'theme/theme.dart';
import 'ui/toast.dart';
import 'words/words.dart';

/// The whole app, on what it is given: a client, the steps that the device's back undoes, and the
/// device. A test gives it its own.
class FoldBotsApp extends StatefulWidget {
  const FoldBotsApp({required this.client, required this.history, required this.device, super.key});
  final Client client;
  final PageHistory history;
  final Device device;

  @override
  State<FoldBotsApp> createState() => _FoldBotsAppState();
}

class _FoldBotsAppState extends State<FoldBotsApp> {
  late final _router = AppRouter(widget.history);
  late final _themes = ThemeStore(widget.device);
  final _toaster = Toaster();

  @override
  void dispose() {
    _router.dispose();
    _themes.dispose();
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
      child: ClientScope(
        client: widget.client,
        child: RouterScope(
          router: _router,
          child: ToastLayer(
            toaster: _toaster,
            child: ScrollConfiguration(
              behavior: const _Scrolls(),
              child: Overlay.wrap(
                child: Select(
                  (state) => state.space != null,
                  builder: (context, hasSpace, _) => hasSpace ? const Shell() : const EntryScreen(),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

/// As the React app: no bar beside what scrolls, and nothing drawn past its end.
class _Scrolls extends ScrollBehavior {
  const _Scrolls();

  @override
  Widget buildScrollbar(BuildContext context, Widget child, ScrollableDetails details) => child;
  @override
  Widget buildOverscrollIndicator(BuildContext context, Widget child, ScrollableDetails details) => child;
}

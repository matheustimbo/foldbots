import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../words/sentences.dart';
import '../../words/words.dart';

/// What the app says instead of the space, while it has none: `EntryPage.tsx`, and `Splash` of `App.tsx`. Only the
/// sentences of a client on its way are here yet.
class EntryScreen extends StatelessWidget {
  const EntryScreen({super.key});

  @override
  Widget build(BuildContext context) => Select(
    (state) => (state.status, state.closed),
    builder: (context, connection, _) {
      final (status, closed) = connection;
      return SplashText(switch (status) {
        ConnectionStatus.outdated => t.app.outdated,
        ConnectionStatus.offline => closedText(closed) ?? t.app.reconnecting,
        _ => closedText(closed) ?? t.app.connecting,
      });
    },
  );
}

/// One sentence in the middle of the screen.
class SplashText extends StatelessWidget {
  const SplashText(this.text, {super.key});
  final String text;

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: context.fold.color.listBackground,
    child: Center(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Semantics(liveRegion: true, child: Text(text, textAlign: TextAlign.center)),
      ),
    ),
  );
}

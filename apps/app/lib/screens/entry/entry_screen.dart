import 'package:flutter/widgets.dart';

import '../../store/client.dart';
import '../../store/select.dart';
import '../../theme/theme.dart';
import '../../words/words.dart';

/// What the app says instead of the space, while it has none: `EntryPage.tsx`, and `Splash` of
/// `App.tsx`. The way in with a link, and a device that was shut out, come with the client.
class EntryScreen extends StatelessWidget {
  const EntryScreen({super.key});

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: context.fold.color.listBackground,
    child: Center(
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Select(
          (state) => state.status,
          builder: (context, status, _) => Semantics(
            liveRegion: true,
            child: Text(switch (status) {
              ConnectionStatus.outdated => t.app.outdated,
              ConnectionStatus.offline => t.app.reconnecting,
              _ => t.app.connecting,
            }, textAlign: TextAlign.center),
          ),
        ),
      ),
    ),
  );
}

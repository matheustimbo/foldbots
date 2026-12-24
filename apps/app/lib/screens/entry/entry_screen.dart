import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../platform/device.dart';
import '../../store/select.dart';
import '../../text/names.dart';
import '../../theme/theme.dart';
import '../../ui/press.dart';
import '../../ui/toast.dart';
import '../../words/sentences.dart';
import '../../words/words.dart';
import '../table.dart';
import 'door.dart';
import 'no_contact.dart';
import 'with_link_native.dart' if (dart.library.js_interop) 'with_link_web.dart';

/// What the app says instead of the space, while it has none: `EntryPage.tsx`, and `Screen` and `Splash` of `App.tsx`.
class EntryScreen extends StatefulWidget {
  const EntryScreen({super.key});

  @override
  State<EntryScreen> createState() => _EntryScreenState();
}

class _EntryScreenState extends State<EntryScreen> {
  late final _shown = ClientScope.of(context);
  late final _toaster = Toaster.of(context);

  /// What this device is called, from when it got in until the space is there to say so over.
  String? _called;

  @override
  void initState() {
    super.initState();
    _shown.addListener(_changed);
    // What it tells is above this in the tree, which is being built.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _changed();
    });
  }

  @override
  void dispose() {
    _shown.removeListener(_changed);
    super.dispose();
  }

  /// It hears of the space before the app puts it in the place of this screen.
  void _changed() {
    final ClientState(:entry, :space) = _shown.state;
    if (entry is EntryPaired) _called = entry.name;
    if (_called case final called? when space != null) {
      _called = null;
      _toaster.say(t.entry.paired(isolate(displayName(called))));
    }
  }

  @override
  Widget build(BuildContext context) => Select(
    (state) => (state.entry, state.status, state.closed),
    builder: (context, at, _) {
      final (entry, status, closed) = at;
      return switch (entry) {
        EntryNaming(:final name) => DoorPage(
          child: withWayBack(context, namingLetter(name: name, entering: false), entering: false),
        ),
        EntryPairing(:final name) => DoorPage(
          child: withWayBack(context, namingLetter(name: name, entering: true), entering: true),
        ),
        EntryAlreadyIn() => DoorPage(child: alreadyInLetter()),
        EntryBarred() => DoorPage(child: withLink(context, refusedLetter(entry), barred: entry)),
        EntryPaired() || null when status == ConnectionStatus.outdated => SplashText(
          t.app.outdated,
          reload: ThisDevice.of(context).reload,
        ),
        EntryPaired() || null when closedText(closed) != null => SplashText(closedText(closed)!),
        EntryPaired(:final name) => DoorPage(
          child: withWayBack(context, namingLetter(name: name, entering: true), entering: true),
        ),
        null when status == ConnectionStatus.offline || isWritingLink(context) => DoorPage(
          child: withLink(context, const NoContact()),
        ),
        null => SplashText(t.app.connecting),
      };
    },
  );
}

/// One sentence in the middle of the screen.
class SplashText extends StatelessWidget {
  const SplashText(this.text, {this.reload, super.key});
  final String text;

  /// Runs the app anew. Nothing was read or written yet: there is nothing to lose, and one press does it.
  final VoidCallback? reload;

  @override
  Widget build(BuildContext context) => ColoredBox(
    color: context.fold.color.listBackground,
    child: Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(16) + MediaQuery.paddingOf(context),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            Semantics(container: true, liveRegion: true, child: Text(text, textAlign: TextAlign.center)),
            if (reload case final reload?)
              Press(
                onPress: reload,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(minHeight: Sizes.touch),
                  child: Center(
                    widthFactor: 1,
                    heightFactor: 1,
                    child: Text(
                      t.app.reload,
                      style: TextStyles.hintStrong.copyWith(decoration: TextDecoration.underline),
                    ),
                  ),
                ),
              ),
          ],
        ),
      ),
    ),
  );
}

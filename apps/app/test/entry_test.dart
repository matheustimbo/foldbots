import 'package:app/screens/entry/entry_screen.dart';
import 'package:app/shell/shell.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import 'app_kit.dart';

/// What stands on screen: the space, or the door. `App` of `App.tsx`.
void main() {
  setUpAll(loadFonts);

  final open = space([bot('Bento')]);
  for (final (says, state, type) in [
    ('the space, once the client has it', open, Shell),
    ('the door, while there is none', const ClientState(), EntryScreen),
    ('the space, to a device that just came in', open.copyWith(entry: (const EntryPaired('Telefone'),)), Shell),
    (
      'the door, while it still has something to say of a link, with the space there too',
      open.copyWith(entry: (const EntryAlreadyIn(),)),
      EntryScreen,
    ),
  ]) {
    testWidgets('shows $says', (tester) async {
      await showApp(tester, client: FakeClient(state));
      expect(find.byType(type), findsOneWidget);
      expect(find.byType(type == Shell ? EntryScreen : Shell), findsNothing);
    });
  }
}

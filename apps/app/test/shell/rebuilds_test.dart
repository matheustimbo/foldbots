import 'package:app/routes/route.dart';
import 'package:app/store/stand_in.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../app_kit.dart';

/// What an event of the service makes the app build again. The rule of the architecture: only what
/// shows the change.
void main() {
  late StandInClient client;
  setUp(() => client = StandInClient(space([bot('Bento'), bot('Pipa'), bot('Coral')])));

  Finder row(String name) => find.byKey(ValueKey(talkWith(name)));

  testWidgets('a message of one conversation rebuilds its row, and nothing else of the list', (tester) async {
    await showApp(tester, client: client, size: side);
    final rebuilt = await rebuiltBy(
      tester,
      () => client.change((state) => hears(state, talkWith('Pipa'), said('chegou'))),
    );
    expect(find.text('chegou'), findsOneWidget);
    expect(rebuilt, isNotEmpty);
    expect(outside(rebuilt, row('Pipa')), isEmpty);
  });

  testWidgets('and nothing of another conversation that is open', (tester) async {
    await showApp(tester, client: client, size: three, at: TalkRoute(talkWith('Bento')).hash);
    final rebuilt = await rebuiltBy(
      tester,
      () => client.change((state) => hears(state, talkWith('Pipa'), said('chegou'))),
    );
    expect(outside(rebuilt, row('Pipa')), isEmpty);
  });

  testWidgets('an event that nothing on screen shows rebuilds nothing', (tester) async {
    await showApp(tester, client: client, size: side);
    final rebuilt = await rebuiltBy(tester, () => client.change((state) => state.copyWith(spaceFull: false)));
    expect(rebuilt, isEmpty);
  });

  testWidgets('a bot that starts to work moves its row, and the others are not built again', (tester) async {
    await showApp(tester, client: client);
    final rebuilt = await rebuiltBy(
      tester,
      () => client.change((state) => doing(state, 'Coral', BotActivityKnown.working)),
    );
    for (final name in ['Bento', 'Pipa']) {
      final inside = row(name).evaluate().single;
      expect(outside(rebuilt, row(name)), hasLength(rebuilt.length), reason: '$inside');
    }
  });
}

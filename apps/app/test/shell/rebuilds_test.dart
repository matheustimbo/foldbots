import 'package:app/routes/route.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// What an event of the service makes the app build again. The rule of the architecture: only what
/// shows the change.
void main() {
  late FakeClient client;
  setUp(() => client = FakeClient(space([bot('Bento'), bot('Coral'), bot('Pipa')])));

  Finder row(String name) => find.byKey(ValueKey<HomeRowId>((channelId: talkWith(name), botId: botNamed(name))));

  testWidgets('a message of one conversation rebuilds its row, and nothing else of the list', (tester) async {
    await showApp(tester, client: client, size: side);
    final rebuilt = await rebuiltBy(
      tester,
      () => client.change(
        (state) => hears(state, talkWith('Pipa'), said('chegou', author: BotAuthor(botId: botNamed('Pipa')))),
      ),
    );
    expect(find.text('chegou'), findsOneWidget);
    expect(rebuilt, isNotEmpty);
    expect(outside(rebuilt, row('Pipa')), isEmpty);
  });

  testWidgets('and nothing of another conversation that is open', (tester) async {
    await showApp(tester, client: client, size: three, at: TalkRoute(talkWith('Bento')).hash);
    final rebuilt = await rebuiltBy(
      tester,
      () => client.change(
        (state) => hears(state, talkWith('Pipa'), said('chegou', author: BotAuthor(botId: botNamed('Pipa')))),
      ),
    );
    expect(outside(rebuilt, row('Pipa')), isEmpty);
  });

  testWidgets('an event that nothing on screen shows rebuilds nothing', (tester) async {
    await showApp(tester, client: client, size: side);
    final rebuilt = await rebuiltBy(tester, () => client.change((state) => state.copyWith(spaceFull: (false,))));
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

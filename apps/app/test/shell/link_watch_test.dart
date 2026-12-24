import 'package:app/routes/route.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// The page of the link may never be built: its part is fetched late. So nothing here needs the page.
void main() {
  setUpAll(loadFonts);

  FakeClient client() => FakeClient(space([bot('Bento')]).copyWith(devices: ([device('Notebook')],)));

  /// As the page of the devices does.
  Future<void> ask(WidgetTester tester, FakeClient client) async {
    client.askForLink();
    tester.router.go(FixedRoute.addDevice, beside: false);
    await tester.pumpAndSettle();
  }

  /// The service made it, for five minutes.
  void answer(FakeClient client) => client.reply(
    client.idOf<CommandMakeDeviceLink>(),
    DeviceLinkMade(
      linkId: const DeviceLinkId('link-1'),
      code: DeviceLinkCode('made-up'.padRight(22, 'x')),
      endsAt: sampleTime(client.clock() ~/ 1000 + 300),
    ),
  );

  testWidgets('a link that comes after the owner went back is ended, whether its page was built or not', (
    tester,
  ) async {
    final asked = client();
    await showApp(tester, client: asked, at: '#/ajustes/aparelhos');
    await ask(tester, asked);
    expect(asked.state.link, isA<LinkMaking>(), reason: 'asking for it, and going to its page, keeps it');
    tester.router.up();
    await tester.pumpAndSettle();
    expect(asked.state.link, isNull);
    answer(asked);
    await tester.pumpAndSettle();
    expect(asked.state.link, isNull);
    expect(asked.commandsOf<EndDeviceLink>().single.linkId, const DeviceLinkId('link-1'));
  });

  testWidgets('a link that comes while the owner is there opens, and stays open for them to come back to', (
    tester,
  ) async {
    final asked = client();
    await showApp(tester, client: asked, at: '#/ajustes/aparelhos');
    await ask(tester, asked);
    answer(asked);
    await tester.pumpAndSettle();
    expect(asked.state.link, isA<LinkOpen>());
    tester.router.up();
    await tester.pumpAndSettle();
    expect(asked.state.link, isA<LinkOpen>());
    expect(asked.commandsOf<EndDeviceLink>(), isEmpty);
  });

  testWidgets('a link is left too when the service stops having devices, with the address as it was', (tester) async {
    final asked = client();
    await showApp(tester, client: asked, at: '#/ajustes/aparelhos');
    await ask(tester, asked);
    asked.change((state) => state.copyWith(devices: (null,)));
    await tester.pumpAndSettle();
    expect(tester.router.value, FixedRoute.addDevice);
    expect(asked.state.link, isNull);
  });

  testWidgets('a link that was asked for before the space came back elsewhere is left', (tester) async {
    final asked = client()..askForLink();
    await showApp(tester, client: asked);
    expect(asked.state.link, isNull);
  });
}

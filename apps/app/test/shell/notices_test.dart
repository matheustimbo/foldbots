import 'package:app/screens/home/home_screen.dart';
import 'package:app/shell/notices.dart';
import 'package:app/store/memory.dart';
import 'package:app/text/names.dart';
import 'package:app/ui/still.dart';
import 'package:app/words/time.dart';
import 'package:app/words/words.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// The strip of what another device did: `Notices.tsx`.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = () => noon);
  tearDown(() => deviceNow = DateTime.now);

  late FakeClient client;
  Future<void> show(WidgetTester tester, ClientState state, {Size size = phone, double textScale = 1}) async {
    client = FakeClient(state.copyWith(clientId: (const ClientId('me'),)));
    await showApp(tester, client: client, size: size, textScale: textScale);
    await tester.pump(answerGuard);
  }

  Future<void> press(WidgetTester tester, String says) async {
    await tester.tap(find.text(says));
    await tester.pumpAndSettle();
  }

  final when = cameInAt(minutesBefore(10), noon);

  group('a device that came in', () {
    final state = space([bot('Bento')])
        .copyWith(devices: ([device('Telefone azul'), device('Tablet', by: 'Telefone azul')],));

    testWidgets('is told one at a time, with who let it in', (tester) async {
      await show(tester, state);
      expect(find.text(t.newcomer.says(isolate('Telefone azul'))), findsOneWidget);
      expect(find.text('${t.newcomer.oneOf(2)} $when'), findsOneWidget);
      await press(tester, t.newcomer.mine);
      expect(client.commandsOf<NoticeDevice>().single.clientId, const ClientId('device-Telefone azul'));
      expect(find.text(t.newcomer.says(isolate('Tablet'))), findsOneWidget);
      expect(find.text(t.newcomer.by(when, isolate('Telefone azul'))), findsOneWidget);
    });

    testWidgets('gives the focus to the title when the last one goes', (tester) async {
      await show(tester, state.copyWith(devices: ([device('Telefone azul')],)));
      await press(tester, t.newcomer.mine);
      expect(find.byType(HomeScreen), findsOneWidget);
      expect(find.text(t.newcomer.mine), findsNothing);
      expect(FocusManager.instance.primaryFocus!.debugLabel, 'the name of the space');
    });

    testWidgets('opens on the page of the devices when the owner does not know it', (tester) async {
      await show(tester, state, size: side);
      final context = tester.element(find.byType(NoticesStrip));
      await press(tester, t.newcomer.notMine);
      expect(OpenDevice.of(context).value, const ClientId('device-Telefone azul'));
      expect(client.commands, isEmpty);
    });

    testWidgets('is not told again for what does not change it', (tester) async {
      await show(tester, state);
      final rebuilt = await rebuiltBy(
        tester,
        () => client.change((state) => doing(state, 'Bento', BotActivityKnown.idle)),
      );
      final strip = find.byType(NoticesStrip);
      expect(rebuilt.where((each) => outside([each], strip).isEmpty), isEmpty);
    });
  });

  group('a bot in a folder of the owner', () {
    testWidgets('is told by its name and its folder, and dismissed by what was read', (tester) async {
      await show(tester, space([inFolder('Bento')]));
      expect(find.text(t.folderNotice.works(isolate('Bento'), isolate('fotos'))), findsOneWidget);
      await press(tester, t.newcomer.mine);
      expect(client.commandsOf<NoticeBots>().single.notices.single.noticeId, const FolderNoticeId('n1'));
    });

    testWidgets('is one of several of the same device', (tester) async {
      await show(tester, space([inFolder('Bento'), inFolder('Pipa', notice: leftIn('site', id: 'n2'))]));
      expect(find.text(t.folderNotice.several(2)), findsOneWidget);
      expect(find.textContaining(t.newBot.list([isolate('Bento'), isolate('Pipa')])), findsOneWidget);
    });

    testWidgets('leads to its own page when it was not the owner', (tester) async {
      await show(tester, space([inFolder('Bento')]));
      await press(tester, t.newcomer.notMine);
      expect(find.byType(HomeScreen), findsNothing);
      expect(client.commands, isEmpty);
    });

    testWidgets('reads what waits behind it only when the owner asks', (tester) async {
      await show(tester, space([inFolder('Bento', notice: leftIn('fotos', waiting: 2))]));
      final more = t.folderNotice.waiting(2);
      expect(find.text(more), findsOneWidget);
      expect(client.commandsOf<ReadFolderNotices>(), isEmpty);
      await press(tester, more);
      expect(client.commandsOf<ReadFolderNotices>().single.botId, botNamed('Bento'));
      expect(find.bySemanticsLabel(t.folderNotice.reading), findsOneWidget);
      final first = client.state.bots.single.folderNotice!;
      client.reply(
        client.idOf<ReadFolderNotices>(),
        FolderNoticesRead(
          botId: botNamed('Bento'),
          notices: [
            first,
            leftIn('site', id: 'n0'),
          ],
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining(isolate('site')), findsOneWidget);
    });
  });

  testWidgets('nothing is cut at 200% text, at any width', (tester) async {
    final state = space([inFolder('Bento com um nome bem comprido', notice: leftIn('fotos-da-familia', waiting: 2))])
        .copyWith(devices: ([device('Telefone azul da sala de estar')],));
    for (final size in [phone, halves, side, three]) {
      await show(tester, state, size: size, textScale: 2);
      expect(tester.takeException(), isNull, reason: '$size');
    }
  });
}

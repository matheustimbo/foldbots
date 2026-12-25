import 'package:app/routes/route.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/screens/panel/panel_screen.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/letter.dart';
import 'package:app/screens/talk/talk_header.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/theme/theme.dart';
import 'package:app/ui/carry.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../talk/talk_kit.dart';

// The profile: who the owner talks to, over the conversation until there is room for both.

void main() {
  setUpAll(loadFonts);

  AppRoute route(WidgetTester tester) => tester.router.value;
  final profile = find.byType(PanelScreen);
  Finder inProfile(Finder finder) => find.descendant(of: profile, matching: finder);
  Finder who() => find.descendant(of: find.byType(TalkHeader), matching: find.bySemanticsLabel('Sobre Bento'));
  Finder close() => find.bySemanticsLabel(t.profile.close);

  Future<void> openProfile(WidgetTester tester) async {
    await tester.tap(who().hitTestable().first);
    await tester.pumpAndSettle();
    expect(profile, findsOneWidget);
  }

  FakeClient long() => bento(
    messages: [for (var i = 0; i < 40; i++) aMessage('m$i', channel: 'c1', bot: 'bento', text: 'Linha $i')],
  );

  testWidgets('opens from the face, and every way back leaves the conversation as it was', (tester) async {
    final client = long();
    await openTalk(tester, client);
    await write(tester, 'um rascunho');
    await tester.drag(find.textContaining('Linha', findRichText: true).hitTestable().first, const Offset(0, 300));
    await tester.pumpAndSettle();
    final row = find.textContaining('Linha', findRichText: true).hitTestable().first;
    String said(Finder row) => tester.widget<RichText>(row).text.toPlainText();
    final (words, at) = (said(row), tester.getTopLeft(row));
    for (final back in <Future<void> Function()>[
      () => tester.tap(close()),
      () => tester.sendKeyEvent(LogicalKeyboardKey.escape),
      () => tester.binding.handlePopRoute(),
    ]) {
      await openProfile(tester);
      expect(route(tester), const TalkRoute(ChannelId('c1')));
      expect(find.byType(Composer).hitTestable(), findsNothing);
      await back();
      await tester.pumpAndSettle();
      expect(profile, findsNothing);
      expect(route(tester), const TalkRoute(ChannelId('c1')));
      final now = find.textContaining('Linha', findRichText: true).hitTestable().first;
      expect((said(now), tester.getTopLeft(now), inField(tester)), (words, at, 'um rascunho'));
    }
  });

  testWidgets('says the job, the name, the folder, the state and whether it is a favourite', (tester) async {
    final client = bento();
    client.change(
      (state) => state.copyWith(
        bots: [aBot('bento', name: 'Bento', job: 'Convites', pinned: true)],
        spaces: const [Space(spaceId: SpaceId('space-1'), name: 'Oficina')],
      ),
    );
    await openTalk(tester, client);
    await tester.tap(find.textContaining('Convites', findRichText: true).hitTestable().first);
    await tester.pumpAndSettle();
    expect(profile, findsOneWidget);
    expect(client.commandsOf<ReadBotSettings>().single.botId, const BotId('bento'));
    client.change(
      (state) => state.copyWith(
        settings: {
          const BotId('bento'): const SettingsRead(
            isStale: false,
            settings: BotSettings(
              folder: FolderPath('Projetos/convites'),
              acts: ActsKnown.directly,
              publishes: PublishesKnown.asksToSend,
              strength: StrengthKnown.strongest,
            ),
          ),
        },
      ),
    );
    await tester.pumpAndSettle();
    expect(
      texts(tester, profile),
      containsAllInOrder([
        'Convites',
        'Bento',
        'Editar Bento',
        'Pasta',
        'Projetos\u00a0\u203a convites',
        t.profile.state,
      ]),
    );
    expect(texts(tester, profile), containsAllInOrder([t.profile.favorite, t.profile.yes, t.settings.look]));
  });

  testWidgets('leads to the page that edits the bot, and that one back to the profile', (tester) async {
    await openTalk(tester, bento());
    await openProfile(tester);
    await tester.tap(inProfile(find.textContaining('Editar')));
    await tester.pumpAndSettle();
    expect(route(tester), isA<EditBotRoute>());
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect((route(tester), profile.evaluate().length), (const TalkRoute(ChannelId('c1')), 1));
    await tester.tap(close());
    await tester.pumpAndSettle();
    await goTo(tester, null);
    await goTo(tester, 'c1');
    expect(profile, findsNothing, reason: 'it was closed since');
  });

  testWidgets('a request under it was not seen, and locks its answers again as the owner is back', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    await openProfile(tester);
    await comes(tester, client, push());
    await steady(tester, client);
    expect(hears(tester, 'Aprovar'), isNull);
    await tester.tap(close());
    await tester.pump();
    await tester.pump();
    final open = find.byType(ClosedLetter);
    expect(open, findsOneWidget);
    final before = client.commands.length;
    await tester.tap(open);
    await tester.pump();
    expect(find.byType(Letter), findsNothing, reason: 'it came under the finger just now');
    expect(client.commandsOf<AnswerBotRequest>(), isEmpty);
    expect(client.commands.length, before);
  });

  testWidgets('goes away when the window has room for both, and does not come back', (tester) async {
    await openTalk(tester, bento());
    await openProfile(tester);
    resize(tester, three);
    await tester.pumpAndSettle();
    expect(profile, findsOneWidget);
    expect(close(), findsNothing);
    expect(find.byType(Composer).hitTestable(), findsOneWidget);
    resize(tester, phone);
    await tester.pumpAndSettle();
    expect(profile, findsNothing);
  });

  testWidgets('stands over the conversation alone beside the list', (tester) async {
    await openTalk(tester, bento(), size: side);
    await openProfile(tester);
    expect(tester.getRect(profile), tester.getRect(find.byType(TalkScreen)));
    expect(find.byType(HomeScreen).hitTestable(), findsOneWidget);
  });

  testWidgets('of a channel, says who is in it', (tester) async {
    await openTalk(
      tester,
      bento(
        channels: [
          aChannel('team', name: 'Equipe', bots: ['bento']),
        ],
      ),
      at: '#/c/team',
    );
    await tester.tap(find.bySemanticsLabel('Sobre #Equipe').hitTestable().first);
    await tester.pumpAndSettle();
    expect(texts(tester, profile), containsAllInOrder(['#Equipe', 'Quem está aqui', 'Bento']));
  });

  testWidgets('its face goes there and back, and a press in the middle leaves nothing over the page', (tester) async {
    await showApp(tester, client: bento(), at: '#/c/c1', moves: true);
    await tester.pump(const Duration(seconds: 2));
    CarryLayerState carry() => tester.state(find.byType(CarryLayer));
    for (final wait in [40, 160, 600]) {
      await tester.tap(who().hitTestable().first);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 16));
      expect(carry().carries, isTrue, reason: 'open after $wait');
      await tester.pump(Duration(milliseconds: wait));
      await tester.tap(close());
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 16));
      expect(carry().carries, isTrue, reason: 'back after $wait');
      expect(who().hitTestable(), findsWidgets, reason: 'the conversation takes a press at once');
      await tester.pump(Duration(milliseconds: wait));
    }
    for (var i = 0; i < 40; i++) {
      await tester.pump(const Duration(milliseconds: 16));
    }
    expect((carry().carries, profile.evaluate().length), (false, 0));
  });

  testWidgets('nothing of it is cut at 320 px, with the text at 200%, and each press is large enough', (tester) async {
    await openTalk(tester, bento(requests: [push()]), size: const Size(320, 700), textScale: 2);
    await openProfile(tester);
    expect(tester.takeException(), isNull);
    expect(tester.getSize(close()).shortestSide, greaterThanOrEqualTo(Sizes.touch));
  });

  testWidgets(
    'opening appearance from the profile goes back to the conversation, and from a direct address to settings',
    (tester) async {
      expect(t.profile.close, 'Fechar perfil');
      await openTalk(tester, bento());
      await openProfile(tester);
      await tester.tap(inProfile(find.text(t.settings.look)));
      await tester.pumpAndSettle();
      expect(route(tester), FixedRoute.look);
      await tester.tap(find.bySemanticsLabel(t.newBot.back));
      await tester.pumpAndSettle();
      expect(route(tester), const TalkRoute(ChannelId('c1')));

      await tester.pumpWidget(const SizedBox());
      await showApp(tester, client: bento(), at: FixedRoute.look.hash);
      await tester.pumpAndSettle();
      await tester.tap(find.bySemanticsLabel(t.devices.back));
      await tester.pumpAndSettle();
      expect(route(tester), FixedRoute.settings);
    },
  );
}

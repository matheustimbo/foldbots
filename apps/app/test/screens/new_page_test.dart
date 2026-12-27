import 'package:app/platform/device.dart';
import 'package:app/routes/route.dart';
import 'package:app/screens/deferred.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/screens/new_bot/controls.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:app/screens/update/band.dart';
import 'package:app/store/memory.dart';
import 'package:app/ui/line_field.dart';
import 'package:app/words/time.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';
import '../kit.dart' as kit;
import 'bots_kit.dart';
import 'talk/talk_kit.dart' as talk;
import 'update_kit.dart';

/// The band over the app while the version changes, and the page that loads itself again with nothing of the owner's
/// lost: `update.test.tsx`.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = () => updateNow);
  tearDown(() => deviceNow = DateTime.now);

  const second = Duration(seconds: 1);
  final words = t.update.band;
  final building = updates['building']!();
  late TestDevice device;
  setUp(() => device = TestDevice()..reloads = 0);

  Future<void> open(WidgetTester tester, FakeClient client, {String at = '#/', Size size = phone}) async {
    await showApp(tester, client: client, at: at, size: size, device: device);
  }

  Future<FakeClient> opened(WidgetTester tester, {String at = '#/', HeldUpdate? update, ClientState? state}) async {
    final client = FakeClient((state ?? updating(building)).copyWith(update: update ?? building));
    await open(tester, client, at: at);
    return client;
  }

  Future<void> becomes(WidgetTester tester, FakeClient client, HeldUpdate update) async {
    client.change((state) => state.copyWith(update: update, status: ConnectionStatus.live, closed: (null,)));
    await tester.pumpAndSettle();
  }

  /// The service stops, and comes back on another version.
  final newer = updates['done']!().copyWith(first: versionNow, hasArrived: false);
  Future<void> change(WidgetTester tester, FakeClient client) async {
    client.change((state) => state.copyWith(update: updates['changing']!(), status: ConnectionStatus.offline));
    await tester.pumpAndSettle();
    expect(device.reloads, 0, reason: 'until it is back there is no page to load');
    await becomes(tester, client, newer);
  }

  Future<void> looks(WidgetTester tester) async {
    for (var i = 0; i < 4; i++) {
      await tester.pump(second);
    }
    await tester.pumpAndSettle();
  }

  bool says(String text) => find.text(text).evaluate().isNotEmpty;
  bool waits() => says(words.back.says);

  final copies = <String>[];
  setUp(copies.clear);
  void hearsCopies(WidgetTester tester) {
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copies.add((call.arguments as Map)['text'] as String);
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
  }

  Future<void> press(WidgetTester tester, String text) async {
    await tester.tap(find.text(text));
    await tester.pump(const Duration(milliseconds: 100));
  }

  group('while the version changes', () {
    testWidgets('a band says so in place of what a lost connection says', (tester) async {
      final client = await opened(tester);
      expect(find.byType(Band), findsNothing);
      client.change((state) => state.copyWith(update: updates['changing']!()));
      await tester.pumpAndSettle();
      expect(says(words.changing.says), isTrue);
      for (final status in [ConnectionStatus.offline, ConnectionStatus.connecting]) {
        client.change((state) => state.copyWith(status: status));
        await tester.pumpAndSettle();
        expect((says(words.changing.says), says(t.app.reconnecting)), (true, false), reason: '$status');
      }
    });

    testWidgets('a conversation says nothing of the connection either', (tester) async {
      final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      client.change((state) => state.copyWith(update: updates['changing']!(), status: ConnectionStatus.offline));
      await tester.pumpAndSettle();
      expect((says(words.changing.says), says(t.app.reconnecting)), (true, false));
    });

    testWidgets('a connection that was lost before the service said so is a lost connection', (tester) async {
      final client = await opened(tester);
      client.change((state) => state.copyWith(status: ConnectionStatus.offline));
      await tester.pumpAndSettle();
      expect((find.byType(Band).evaluate().length, says(t.app.reconnecting)), (0, true));
    });

    testWidgets('the page of updates says it in its card, with no band', (tester) async {
      await opened(tester, at: FixedRoute.update.hash, update: updates['changing']!());
      expect(find.byType(Band), findsNothing);
      expect(says(t.update.going.changing), isTrue);
    });

    testWidgets('after too long it says what to run', (tester) async {
      await opened(tester, update: updates['late']!());
      expect((says(words.late.says), says(t.update.status)), (true, true));
    });

    testWidgets('what is open stays as it is under the band, and nothing is over the top of the screen', (
      tester,
    ) async {
      tester.view.padding = const FakeViewPadding(top: 40);
      addTearDown(tester.view.resetPadding);
      final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      await tester.enterText(find.byType(EditableText), 'Quase pronto');
      final field = tester.state(find.byType(EditableText));
      final under = find.byKey(const ValueKey('under the band'));
      double head() => tester.getRect(find.text('Bento').first).top - tester.getRect(under).top;
      final before = head();
      client.change((state) => state.copyWith(update: updates['changing']!()));
      await tester.pumpAndSettle();
      expect(tester.state(find.byType(EditableText)), same(field));
      expect(tester.getRect(find.text(words.changing.says)).top, greaterThanOrEqualTo(40));
      expect(head(), before - 40, reason: 'the band has the top of the screen, and the head leaves no room for it');
      expect(tester.takeException(), isNull);
    });

    testWidgets('a message stays in its field, and an answer is not kept for later', (tester) async {
      final client = talk.bento(requests: [talk.push()]);
      client.change((state) => state.copyWith(update: updates['changing']!()));
      await open(tester, client, at: '#/c/c1');
      await talk.steady(tester, client);
      await tester.enterText(talk.composerField, 'Uma ideia para depois');
      await talk.send(tester);
      expect(client.commandsOf<PostMessage>(), isEmpty);
      expect(client.commandsOf<AnswerBotRequest>(), isEmpty);
      expect(tester.widget<EditableText>(talk.composerField).controller.text, 'Uma ideia para depois');
      expect(toasterOf(tester).value, t.update.cannotSend);
      await talk.press(tester, t.request.approve(ApprovalKnown.approveOnce));
      expect(client.commandsOf<AnswerBotRequest>(), isEmpty);
      expect(toasterOf(tester).value, t.update.cannotAnswer);
    });
  });

  group('the service back on another version', () {
    testWidgets('has the page load itself again once when nothing is lost, and it says so after', (tester) async {
      final client = await opened(tester);
      await change(tester, client);
      expect((device.reloads, device.notes['foldbots.updated']), (1, '1'));
      await looks(tester);
      expect(device.reloads, 1);
      expect(find.byType(Band), findsNothing);
    });

    testWidgets('is told once to the owner by the page that came', (tester) async {
      final client = await opened(tester, update: updates['done']!());
      expect(toasterOf(tester).value, t.update.arrived('28\u00a0de\u00a0dezembro'));
      expect(client.state.update.hasArrived, isFalse);
      await tester.pump(const Duration(seconds: 6));
      expect(toasterOf(tester).value, isNull);
      expect(device.reloads, 0);
    });

    testWidgets('is told on the page of updates by its card', (tester) async {
      await opened(tester, at: FixedRoute.update.hash, update: updates['done']!());
      expect((toasterOf(tester).value, says(t.update.done.head)), (null, true));
    });

    testWidgets('leaves the page as it is when it is the same version, and on a device that loads no page', (
      tester,
    ) async {
      final client = await opened(tester);
      client.change((state) => state.copyWith(update: updates['changing']!(), status: ConnectionStatus.offline));
      await becomes(tester, client, updates['wentBack']!());
      await looks(tester);
      expect((device.reloads, waits()), (0, false));
      device = TestDevice();
      await tester.pumpWidget(const SizedBox());
      final native = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      await tester.enterText(find.byType(EditableText), 'Quase pronto');
      await becomes(tester, native, newer);
      await looks(tester);
      expect(waits(), isFalse);
    });

    testWidgets('waits for the answer to what the owner asked for, which is no text', (tester) async {
      final client = await opened(tester, state: updating(building, devices: [kit.device('Telefone azul')]));
      await tester.pump(second);
      await press(tester, t.newcomer.mine);
      final asked = client.idOf<NoticeDevice>();
      await change(tester, client);
      await looks(tester);
      expect((device.reloads, waits()), (0, false));
      client.accept(asked);
      await looks(tester);
      expect(device.reloads, 1);
    });

    testWidgets('waits for a connection, for the service gives the page', (tester) async {
      final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      await tester.enterText(find.byType(EditableText), 'Quase pronto');
      await change(tester, client);
      client.change((state) => state.copyWith(status: ConnectionStatus.offline));
      await tester.enterText(find.byType(EditableText), '');
      await looks(tester);
      expect(device.reloads, 0);
      client.change((state) => state.copyWith(status: ConnectionStatus.live));
      await looks(tester);
      expect(device.reloads, 1);
    });

    testWidgets('does not take the page from who erased one text to write another', (tester) async {
      final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      final field = find.byType(EditableText);
      await tester.enterText(field, 'Quase pronto');
      await change(tester, client);
      await tester.enterText(field, '');
      await tester.pump(const Duration(milliseconds: 1100));
      await tester.enterText(field, 'Melhor assim');
      await looks(tester);
      expect((device.reloads, waits()), (0, true));
      await tester.enterText(field, '');
      await looks(tester);
      expect(device.reloads, 1);
    });

    testWidgets('loads again once the message is taken, and not before', (tester) async {
      final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      await tester.enterText(find.byType(EditableText), 'Quase pronto');
      await change(tester, client);
      await talk.send(tester);
      await looks(tester);
      expect(device.reloads, 0);
      client.accept(client.idOf<PostMessage>());
      await looks(tester);
      expect(device.reloads, 1);
    });

    testWidgets('asks before a text is lost, and one press is enough once it was copied', (tester) async {
      hearsCopies(tester);
      final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      final field = find.byType(EditableText);
      await tester.enterText(field, 'Quase pronto');
      await change(tester, client);
      await press(tester, words.reload);
      expect((device.reloads, says(words.back.loses)), (0, true));
      await press(tester, words.confirm);
      expect(device.reloads, 0, reason: 'too soon after the first');
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pump();
      expect((says(words.back.hint), AppOf(tester).router.value), (true, TalkRoute(talkWith('Bento'))));
      await press(tester, words.copy);
      expect(copies, ['Quase pronto']);
      expect(says(t.copy.copied), isTrue);
      // What was written after the copy is not in it, also when the press comes at once.
      await tester.enterText(field, 'Quase pronto, falta o fim');
      await press(tester, words.reload);
      expect(device.reloads, 0);
      await tester.enterText(field, 'Quase pronto');
      await looks(tester);
      if (says(t.update.offer.cancel)) await press(tester, t.update.offer.cancel);
      await press(tester, words.reload);
      expect(device.reloads, 1);
      await looks(tester);
    });

    testWidgets('loses the text at a second press', (tester) async {
      final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      await tester.enterText(find.byType(EditableText), 'Quase pronto');
      await change(tester, client);
      await press(tester, words.reload);
      await tester.pump();
      await tester.pump(second);
      await press(tester, words.confirm);
      expect(device.reloads, 1);
    });
  });

  testWidgets('a press on "Recarregar" as the connection goes loses nothing', (tester) async {
    final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
    await tester.enterText(find.byType(EditableText), 'Quase pronto');
    await change(tester, client);
    await press(tester, words.reload);
    await tester.pump();
    await tester.pump(second);
    // The button is still on screen: no frame came since.
    client.change((state) => state.copyWith(status: ConnectionStatus.offline));
    await tester.tap(find.text(words.confirm));
    await tester.pump();
    expect(device.reloads, 0);
  });

  group('does not take from the owner', () {
    const typed = 'o que eu escrevi';
    ClientState oficinaOn() => oficina().copyWith(update: building, clientId: (const ClientId('me'),));

    /// Waits with [typed] in it, and gives it whole to who copies it.
    Future<void> holds(WidgetTester tester, FakeClient client) async {
      hearsCopies(tester);
      await change(tester, client);
      await looks(tester);
      expect((device.reloads, waits()), (0, true));
      await press(tester, words.copy);
      expect(copies.single, contains(typed));
      await tester.pump(const Duration(seconds: 4));
    }

    testWidgets('a message, also of another conversation than the one on screen', (tester) async {
      final client = await opened(tester, at: TalkRoute(talkWith('Bento')).hash);
      await tester.enterText(find.byType(EditableText), typed);
      AppOf(tester).router.go(FixedRoute.look, beside: false);
      await tester.pumpAndSettle();
      await holds(tester, client);
    });

    testWidgets('a message in a channel', (tester) async {
      final client = await opened(tester, state: oficinaOn(), at: TalkRoute(oficina().channels.last.channelId).hash);
      await tester.enterText(find.byType(EditableText), typed);
      await holds(tester, client);
    });

    testWidgets('the note of a refusal', (tester) async {
      final client = talk.bento(requests: [talk.push()]);
      client.change((state) => state.copyWith(update: building));
      await open(tester, client, at: '#/c/c1');
      await talk.steady(tester, client);
      await talk.press(tester, t.request.refuse(RefusalKnown.denyWithNote));
      await tester.enterText(find.byType(EditableText).hitTestable().first, typed);
      await tester.pump();
      await holds(tester, client);
    });

    testWidgets('an answer half filled in', (tester) async {
      final client = talk.bento(requests: [talk.labels()]);
      client.change((state) => state.copyWith(update: building));
      await open(tester, client, at: '#/c/c1', size: const Size(1000, 1400));
      await talk.steady(tester, client);
      await tester.enterText(
        find.descendant(of: find.byType(TalkScreen), matching: find.byType(EditableText)).hitTestable().first,
        typed,
      );
      await tester.pump();
      await holds(tester, client);
    });

    for (final field in ['Nome', 'Função']) {
      testWidgets('a bot being made: $field', (tester) async {
        final served = Served(oficinaOn());
        await open(tester, served.client, at: FixedRoute.newBot.hash);
        await settle(tester, served);
        await tester.write(field, typed);
        await holds(tester, served.client);
      });

      testWidgets('a bot being edited: $field', (tester) async {
        final served = Served(oficinaOn());
        await open(tester, served.client, at: EditBotRoute(EditPart.all, botNamed('Íris')).hash);
        await settle(tester, served);
        await tester.write(field, typed);
        await holds(tester, served.client);
      });
    }

    testWidgets('the name of a channel', (tester) async {
      final client = await opened(tester, state: oficinaOn(), at: FixedRoute.newChannel.hash);
      await tester.enterText(find.byType(EditableText).first, typed);
      await tester.pump();
      await holds(tester, client);
    });

    Future<Served> folders(WidgetTester tester) async {
      final served = Served(oficinaOn());
      await open(tester, served.client, at: FixedRoute.botFolder.hash);
      await settle(tester, served);
      return served;
    }

    testWidgets('the path of a folder', (tester) async {
      final served = await folders(tester);
      await tester.enterText(find.byType(EditableText).first, typed);
      await tester.pump(const Duration(milliseconds: 500));
      await holds(tester, served.client);
    });

    testWidgets('the name of a new folder, while it is written and once it is given', (tester) async {
      final served = await folders(tester);
      await tester.does(button('Projetos'), served);
      await tester.does(button(t.folders.make), served);
      await tester.enterText(find.byType(LineField).last, typed);
      await tester.pump();
      await holds(tester, served.client);
      copies.clear();
      await tester.does(find.widgetWithText(SmallButton, t.folders.makeIt), served);
      await looks(tester);
      expect((device.reloads, waits()), (0, true));
      await press(tester, words.copy);
      expect(copies.single, 'Projetos/$typed');
      await tester.pump(const Duration(seconds: 4));
    });

    testWidgets('a page with a path that they gave up', (tester) async {
      final served = await folders(tester);
      await tester.enterText(find.byType(EditableText).first, 'Projetos/meia palavra');
      await tester.pump(const Duration(milliseconds: 500));
      await settle(tester, served);
      await change(tester, served.client);
      await looks(tester);
      expect(device.reloads, 0);
      await tester.enterText(find.byType(EditableText).first, '');
      await tester.pump(const Duration(milliseconds: 500));
      await settle(tester, served);
      await looks(tester);
      expect(device.reloads, 1);
    });
  });

  group('a part of the page that is gone', () {
    final part = Part(() async => throw StateError('gone'));

    testWidgets('is no lost connection while there is one, and is told of after a second try', (tester) async {
      final client = FakeClient(updating(updates['current']!()));
      Widget page({required bool shows}) => KeepsMemory(
        child: Builder(
          builder: (context) => shows ? Deferred(part, () => const Text('A página')) : const Text('Outra'),
        ),
      );
      await showWidget(tester, page(shows: true), client: client);
      final gone = GoneParts.maybeOf(tester.element(find.byType(Deferred)))!;
      await tester.pump();
      expect((says(t.app.reconnecting), gone.isEmpty), (false, true));
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      expect((says(t.app.reconnecting), gone.isEmpty), (false, false));
      client.change((state) => state.copyWith(status: ConnectionStatus.offline));
      await tester.pump();
      expect(says(t.app.reconnecting), isTrue);
      client.change((state) => state.copyWith(update: updates['changing']!()));
      await tester.pump();
      expect(says(t.app.reconnecting), isFalse, reason: 'the band says why');
      await showWidget(tester, page(shows: false), client: client);
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      expect(gone.isEmpty, isTrue, reason: 'nobody waits for it any more');
    });

    testWidgets('that fails without a connection is a lost connection, and nothing more', (tester) async {
      final client = FakeClient(updating(updates['current']!()).copyWith(status: ConnectionStatus.offline));
      await showWidget(tester, KeepsMemory(child: Deferred(part, () => const Text('A página'))), client: client);
      final gone = GoneParts.maybeOf(tester.element(find.byType(Deferred)))!;
      await tester.pump(const Duration(seconds: 3));
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      expect((says(t.app.reconnecting), gone.isEmpty), (true, true));
      await tester.pumpWidget(const SizedBox());
      await tester.pump(const Duration(seconds: 3));
    });

    GoneParts goneIn(WidgetTester tester) => GoneParts.maybeOf(tester.element(find.byType(HomeScreen)))!;

    testWidgets('has the page load itself again, once for each version that runs', (tester) async {
      await opened(tester, update: updates['current']!());
      goneIn(tester).add(part);
      await looks(tester);
      expect(device.reloads, 1);
      expect(ThisDevice.takeArrival(device), isFalse, reason: 'no other version came');
      // The page that came does not have it either.
      await tester.pumpWidget(const SizedBox());
      await opened(tester, update: updates['current']!());
      goneIn(tester).add(part);
      await looks(tester);
      expect((device.reloads, goneIn(tester).stays), (1, true));
      // Another version runs now, which may have it.
      await tester.pumpWidget(const SizedBox());
      await opened(tester, update: newer.copyWith(first: versionThen));
      goneIn(tester).add(part);
      await looks(tester);
      expect(device.reloads, 2);
    });

    testWidgets('waits for a text that was not sent', (tester) async {
      final client = await opened(tester, update: updates['current']!(), at: TalkRoute(talkWith('Bento')).hash);
      await tester.enterText(find.byType(EditableText), 'Quase pronto');
      GoneParts.maybeOf(tester.element(find.byType(EditableText)))!.add(part);
      await looks(tester);
      expect(device.reloads, 0);
      expect((waits(), says(words.back.hint)), (false, true), reason: 'no other version came');
      await press(tester, words.reload);
      expect(says(words.back.loses), isTrue);
      await press(tester, t.update.offer.cancel);
      await tester.enterText(find.byType(EditableText), '');
      // The service answered what the page read.
      for (final asked in client.state.pending.keys.toList()) {
        client.reject(asked, CommandRejectionKnown.notFound);
      }
      await looks(tester);
      expect(device.reloads, 1);
    });

    testWidgets('is for the owner to load anew where the browser keeps no note of it', (tester) async {
      device.keepsNotes = false;
      await opened(tester, update: updates['current']!());
      goneIn(tester).add(part);
      await looks(tester);
      expect((device.reloads, goneIn(tester).stays), (0, true), reason: 'it would load for ever');
    });

    testWidgets('waits for the answer to what the owner asked for', (tester) async {
      final state = updating(updates['current']!(), devices: [kit.device('Telefone azul')]);
      final client = await opened(tester, state: state, update: state.update);
      await tester.pump(second);
      await press(tester, t.newcomer.mine);
      final asked = client.idOf<NoticeDevice>();
      goneIn(tester).add(part);
      await looks(tester);
      expect(device.reloads, 0);
      client.accept(asked);
      await looks(tester);
      expect(device.reloads, 1);
    });

    testWidgets('that a new page did not bring leaves it to the owner to load another', (tester) async {
      final client = FakeClient(updating(updates['current']!()));
      final here = await showWidget(tester, KeepsMemory(child: Deferred(part, () => const SizedBox())), client: client);
      here.reloads = 0;
      GoneParts.maybeOf(tester.element(find.byType(Deferred)))!.stays = true;
      await tester.pump(const Duration(seconds: 3));
      await tester.pump();
      expect(says(t.app.outdated), isTrue);
      await tester.tapAt(tester.getCenter(find.text(t.app.reload)));
      expect(here.reloads, 1);
      await tester.pumpWidget(const SizedBox());
      await tester.pump(const Duration(seconds: 3));
    });
  });
}

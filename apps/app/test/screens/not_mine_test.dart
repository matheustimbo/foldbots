import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/screens/devices/device_row.dart';
import 'package:app/screens/not_mine/not_mine_screen.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/still.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';
import 'devices_kit.dart';

/// The page of a bot in a folder that the owner did not choose, as `new-bot.test.tsx` holds it for the React app.
void main() {
  standStill();
  setUpAll(loadFonts);

  late FakeClient client;
  late MemoryHistory history;

  FolderNotice notice(String id, String folder, int minutes, {String by = 'blue', int waiting = 0}) => FolderNotice(
    noticeId: FolderNoticeId(id),
    clientId: deviceId(by),
    deviceName: 'Telefone azul',
    folderName: FolderName(folder),
    at: Timestamp(now.subtract(Duration(minutes: minutes)).toUtc().toIso8601String().replaceFirst('.000', '')),
    waiting: waiting,
  );

  /// The notices of the space become [notices], by the name of the bot, and the bots of [paused] are paused.
  ClientState withNotices(ClientState state, Map<String, FolderNotice> notices, {Set<String> paused = const {}}) =>
      state.copyWith(
        bots: [
          for (final each in state.bots)
            bot(each.name, paused: paused.contains(each.name), folderNotice: notices[each.name]),
        ],
      );

  Future<void> open(
    WidgetTester tester,
    Map<String, FolderNotice> notices, {
    String set = 'four',
    Size size = phone,
    double textScale = 1,
    ClientState Function(ClientState state)? and,
  }) async {
    final state = withNotices(withDevices(devicesOf(set)), notices);
    client = FakeClient(and == null ? state : and(state));
    history = await showApp(tester, client: client, at: FixedRoute.notMine.hash, size: size, textScale: textScale);
    await arrived(tester);
  }

  const solved = 'Já resolvi, tirar o aviso';
  const dismissed = 'Aviso dispensado em todos os aparelhos.';
  Future<void> solve(WidgetTester tester) async {
    await seenLongEnough(tester);
    await press(tester, says(solved));
  }

  /// The service dismisses what was asked last: the bots come without their notices, and then the answer.
  void dismisses() {
    client
      ..change((state) => withNotices(state, const {}))
      ..accept(client.idOf<NoticeBots>());
  }

  bool isHere() => history.hash == FixedRoute.notMine.hash;
  final pipa = {'Pipa': notice('n1', 'convites', 5)};
  final both = {'Pipa': notice('n1', 'convites', 9), 'Bento': notice('n2', 'Áudios', 5)};

  // First, as it opens two pages: the build's parts that one test had come only to that one.
  testWidgets('leads to the device that did it, open, for the owner to remove', (tester) async {
    await open(tester, pipa, set: 'blue');
    await press(tester, says('Remover o aparelho'));
    await arrived(tester);
    expect(history.hash, FixedRoute.devices.hash);
    expect(tester.widget<DeviceRow>(find.byKey(ValueKey(deviceId('blue')))).isOpen, isTrue);
    expect(client.commandsOf<RemoveDevice>(), isEmpty);
  });

  testWidgets('says which bot works where, who put it there, and what to do, in order', (tester) async {
    await open(tester, pipa, set: 'blue');
    expect(says('Não foi você'), findsOneWidget);
    expect(says('Pipa trabalha direto na sua pasta convites.'), findsOneWidget);
    expect(
      says('Isso foi feito no aparelho Telefone azul, hoje às 14:25. Se ele não está com você, faça isto agora:'),
      findsOneWidget,
    );
    expect(textsIn(find.byType(NotMineRows)), [
      ...['Remover o aparelho', 'Telefone azul para de entrar na hora.'],
      ...['Pausar Pipa', 'O que já começou para agora.'],
      ...['Ler o que foi pedido', 'Na conversa de Pipa.'],
    ]);
    expect(says(RegExp('^Olhe o que mudou na pasta')), findsOneWidget);
    expect(says(RegExp('^Se o aparelho foi roubado')), findsOneWidget);
    expect(client.sentCommands, isEmpty, reason: 'the page only shows what to do');
  });

  testWidgets('says that the device left when it did, and leads nowhere then', (tester) async {
    await open(tester, pipa);
    expect(says('Telefone azul já saiu'), findsOneWidget);
    expect(says('Ele não entra mais no FoldBots.'), findsOneWidget);
    expect(find.ancestor(of: says('Telefone azul já saiu'), matching: find.byType(Press)), findsNothing);
  });

  testWidgets('of several bots of one device is one, and leads to the conversation of each', (tester) async {
    await open(tester, both);
    expect(says('2 bots trabalham direto em pastas suas.'), findsOneWidget);
    expect(says('Pausar os 2 bots'), findsOneWidget);
    await press(tester, says('Ler a conversa de Pipa'));
    await arrived(tester);
    expect(history.hash, TalkRoute(talkWith('Pipa')).hash);
  });

  testWidgets('pauses each bot that works, here, and says that they are paused then', (tester) async {
    await open(tester, both);
    await press(tester, says('Pausar os 2 bots'));
    expect({for (final each in client.commandsOf<PauseBot>()) each.botId}, {botNamed('Pipa'), botNamed('Bento')});
    expect(isHere(), isTrue);
    client.change((state) => withNotices(state, both, paused: {'Pipa', 'Bento'}));
    await tester.pump();
    expect(says('Os bots estão em pausa'), findsOneWidget);
    expect(says('Nada começa até você retomar.'), findsOneWidget);
  });

  testWidgets('goes only by a press on what the owner saw', (tester) async {
    await open(tester, pipa);
    await seenLongEnough(tester);
    client.change((state) => withNotices(state, {'Pipa': notice('n2', 'cartazes', 1)}));
    await tester.pump();
    await press(tester, says(solved));
    expect(says('A tela acabou de mudar. Os botões voltam em um segundo.'), findsOneWidget);
    expect(client.commandsOf<NoticeBots>(), isEmpty);
    expect(isHere(), isTrue);
    await solve(tester);
    expect(client.commandsOf<NoticeBots>().single.notices.single.noticeId, const FolderNoticeId('n2'));
    await hushed(tester);
  });

  testWidgets('is said to be dismissed only once the service answers, and the page waits for that', (tester) async {
    await open(tester, pipa);
    await solve(tester);
    expect(says(dismissed), findsNothing);
    expect(isHere(), isTrue);
    expect(says('Pipa trabalha direto na sua pasta convites.'), findsOneWidget);
    expect(tester.getSemantics(says(solved)), isSemantics(isButton: true, hasEnabledState: true, isEnabled: false));
    await press(tester, says(solved));
    expect(client.commandsOf<NoticeBots>(), hasLength(1), reason: 'pressing again sends nothing more');
    dismisses();
    await arrived(tester);
    expect(says(dismissed), findsOneWidget);
    expect(history.hash, FixedRoute.home.hash);
    await hushed(tester);
  });

  testWidgets('keeps what it says while the notice is on its way out', (tester) async {
    await open(tester, pipa);
    await solve(tester);
    // The bots come first, and the answer after them.
    client.change((state) => withNotices(state, const {}));
    await arrived(tester);
    expect(isHere(), isTrue);
    expect(says('Pipa trabalha direto na sua pasta convites.'), findsOneWidget);
    client.accept(client.idOf<NoticeBots>());
    await arrived(tester);
    expect(isHere(), isFalse);
    await hushed(tester);
  });

  testWidgets('says what came of it even when the owner left the page', (tester) async {
    await open(tester, pipa);
    await solve(tester);
    await tester.binding.handlePopRoute();
    await arrived(tester);
    expect(isHere(), isFalse);
    expect(says(dismissed), findsNothing);
    dismisses();
    await tester.pump();
    expect(says(dismissed), findsOneWidget);
    expect(history.hash, FixedRoute.home.hash);
    await hushed(tester);
  });

  testWidgets('leaves the owner where they went when the answer comes', (tester) async {
    await open(tester, both);
    await solve(tester);
    await press(tester, says('Ler a conversa de Pipa'));
    await arrived(tester);
    dismisses();
    await arrived(tester);
    expect(says(dismissed), findsOneWidget);
    expect(history.hash, TalkRoute(talkWith('Pipa')).hash);
    await hushed(tester);
  });

  testWidgets('stays when the service does not dismiss it, and the page says so', (tester) async {
    await open(tester, pipa);
    await solve(tester);
    client.reject(client.idOf<NoticeBots>(), CommandRejectionKnown.invalid);
    await tester.pump();
    await tester.pump();
    expect(says('O serviço não dispensou o aviso. Ele continua aqui.'), findsOneWidget);
    expect(isHere(), isTrue);
    await solve(tester);
    dismisses();
    await arrived(tester);
    expect(says(dismissed), findsOneWidget);
    await hushed(tester);
  });

  testWidgets('stays without a connection, and nothing waits to be sent later', (tester) async {
    await open(tester, pipa);
    client.goesOffline();
    await solve(tester);
    expect(says('Sem conexão com o FoldBots. O aviso continua aqui.'), findsOneWidget);
    expect(isHere(), isTrue);
    expect(client.commandsOf<NoticeBots>(), isEmpty);
    await hushed(tester);
  });

  testWidgets('says nothing of it to a device that was shut out before the answer', (tester) async {
    await open(tester, pipa);
    await solve(tester);
    client.put(const ClientState());
    await tester.pump();
    expect(says(dismissed), findsNothing);
    expect(says('O serviço não dispensou o aviso. Ele continua aqui.'), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('that this device left cannot be dismissed here, and shows what another device did after it', (
    tester,
  ) async {
    final own = notice('n1', 'convites', 9, by: 'cel', waiting: 1);
    await open(tester, {'Pipa': own});
    expect(client.commandsOf<ReadFolderNotices>(), hasLength(1));
    client.reply(
      client.idOf<ReadFolderNotices>(),
      FolderNoticesRead(botId: botNamed('Pipa'), notices: [own, notice('n2', 'cartazes', 5)]),
    );
    await tester.pump();
    expect(says('Pipa trabalha direto na sua pasta cartazes.'), findsOneWidget);
    expect(says('Só outro aparelho seu pode dispensar este aviso.'), findsOneWidget);
    expect(says(solved), findsNothing);
  });

  testWidgets('offers to show those that wait behind it, and only then reads them', (tester) async {
    final first = notice('n1', 'convites', 9, waiting: 2);
    await open(tester, {'Pipa': first});
    expect(client.commandsOf<ReadFolderNotices>(), isEmpty);
    await press(tester, says('Mais 2 pastas'));
    await tester.pump();
    expect(client.commandsOf<ReadFolderNotices>(), hasLength(1));
    expect(find.bySemanticsLabel('Lendo os avisos'), findsOneWidget);
    client.reply(
      client.idOf<ReadFolderNotices>(),
      FolderNoticesRead(
        botId: botNamed('Pipa'),
        notices: [first, notice('n2', 'cartazes', 5), notice('n3', 'recibos', 2)],
      ),
    );
    await tester.pump();
    expect(says(RegExp(r'^Pipa na pasta cartazes\.')), findsOneWidget);
    expect(says(RegExp(r'^Pipa na pasta recibos\.')), findsOneWidget);
  });

  testWidgets('stays when its bot was removed, and offers neither its pause nor its conversation', (tester) async {
    await open(
      tester,
      const {},
      and: (state) => state.copyWith(
        bots: [state.bots.first],
        removedNotices: [
          RemovedBotNotice(
            bot: BotFace(botId: botNamed('Pipa'), name: 'Pipa', look: state.bots.last.look),
            notice: notice('n1', 'convites', 5),
          ),
        ],
      ),
    );
    expect(says('Pipa trabalhou direto na sua pasta convites.'), findsOneWidget);
    expect(says('Pipa já saiu'), findsOneWidget);
    expect(says(RegExp('^Pausar')), findsNothing);
    expect(says(RegExp('^Ler')), findsNothing);
  });

  testWidgets('is nowhere without a notice: the list is', (tester) async {
    await open(tester, const {});
    expect(find.byType(NotMineScreen), findsNothing);
  });

  testWidgets('goes when another device dismisses the notice, without a word', (tester) async {
    await open(tester, pipa);
    client.change((state) => withNotices(state, const {}));
    await arrived(tester);
    expect(find.byType(NotMineScreen), findsNothing);
    expect(says(dismissed), findsNothing);
  });

  testWidgets('is left by Escape, with the notice as it was', (tester) async {
    await open(tester, pipa);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await arrived(tester);
    expect(history.hash, FixedRoute.home.hash);
    expect(client.commandsOf<NoticeBots>(), isEmpty);
  });

  testWidgets('an event that the page does not show rebuilds nothing of it', (tester) async {
    await open(tester, pipa, set: 'blue');
    Future<int> ofPage(void Function() event) async {
      final rebuilt = await rebuiltBy(tester, event);
      return rebuilt.length - outside(rebuilt, find.byType(NotMineScreen)).length;
    }

    expect(await ofPage(() => client.change((state) => state.copyWith(spaceFull: (false,)))), 0);
    expect(await ofPage(() => client.change((state) => hears(state, talkWith('Pipa'), said('chegou')))), 0);
    expect(await ofPage(() => client.seesAgain(deviceId('kitchen'))), 0);
    expect(await ofPage(() => client.change((state) => withNotices(state, pipa, paused: {'Pipa'}))), greaterThan(0));
  });

  testWidgets('a nervous double press sends it once, and a third in the same place does nothing', (tester) async {
    await open(tester, pipa);
    await seenLongEnough(tester);
    final at = tester.getCenter(says(solved));
    await tester.tapAt(at);
    await tester.pump(const Duration(milliseconds: 60));
    await tester.tapAt(at);
    await tester.pump(answerGuard);
    await tester.tapAt(at);
    await tester.pump();
    expect(client.commandsOf<NoticeBots>(), hasLength(1));
  });

  for (final (name, size) in [('phone', phone), ('halves', halves), ('side', side), ('three', three)]) {
    for (final scale in [1.0, 2.0]) {
      testWidgets('nothing is cut at $name with text of ${scale}x', (tester) async {
        await open(tester, {...both, 'Pipa': notice('n1', 'convites', 9, waiting: 2)}, size: size, textScale: scale);
        expect(tester.takeException(), isNull);
        for (final each in find.byType(Text).evaluate()) {
          final box = each.renderObject! as RenderBox;
          final at = box.localToGlobal(Offset.zero);
          expect(at.dx, greaterThanOrEqualTo(0), reason: '$each');
          expect(at.dx + box.size.width, lessThanOrEqualTo(size.width + 0.5), reason: '$each');
        }
      });
    }
  }
}

import 'package:app/routes/history_memory.dart';
import 'package:app/routes/route.dart';
import 'package:app/screens/add_device/qr_code.dart';
import 'package:app/screens/devices/device_row.dart';
import 'package:app/ui/card.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/still.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';
import 'devices_kit.dart';

/// The link that lets another device in, as `devices.test.tsx` holds it for the React app.
void main() {
  standStill();
  setUpAll(loadFonts);

  late FakeClient client;
  late MemoryHistory history;
  late TestDevice device;
  late List<String> copied;

  setUp(() {
    copied = [];
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') copied.add((call.arguments as Map)['text'] as String);
        return null;
      },
    );
  });

  Future<void> open(
    WidgetTester tester, {
    AppRoute at = FixedRoute.devices,
    List<Device>? devices,
    Size size = phone,
    double textScale = 1,
  }) async {
    device = TestDevice();
    client = FakeClient(withDevices(devices ?? devicesOf('four')));
    history = await showApp(tester, client: client, at: at.hash, size: size, device: device, textScale: textScale);
  }

  Future<void> ask(WidgetTester tester) async {
    await press(tester, says('Adicionar aparelho'));
    await arrived(tester);
  }

  /// The page with a link on it.
  Future<void> add(WidgetTester tester, {String? address = 'https://machine.example-tailnet.ts.net'}) async {
    await ask(tester);
    client.makesLink(address: address);
    await tester.pump();
    await tester.pump();
  }

  Future<void> pressAnswer(WidgetTester tester, String text) async {
    await tester.ensureVisible(says(text));
    await seenLongEnough(tester);
    await press(tester, says(text));
  }

  final code = find.byType(QrCode);
  final link = says('machine.example-tailnet.ts.net/pair#${codeOf('link-1')}');
  bool isOnDevices() => history.hash == FixedRoute.devices.hash;

  testWidgets('is made when the owner asks, to point a camera at or to copy whole', (tester) async {
    await open(tester);
    expect(client.commandsOf<CommandMakeDeviceLink>(), isEmpty);
    await ask(tester);
    expect(says('Fazendo o link'), findsOneWidget);
    client.makesLink();
    await tester.pump();
    await tester.pump();
    expect(says('Link para um aparelho'), findsOneWidget);
    expect(says('Vale por 5:00'), findsOneWidget);
    expect(says('Aponte a câmera do outro aparelho para o código.'), findsOneWidget);
    expect(find.bySemanticsLabel('Código com o link para o outro aparelho'), findsOneWidget);
    await tester.ensureVisible(says('Copiar'));
    await press(tester, says('Copiar'));
    expect(copied, ['https://machine.example-tailnet.ts.net/pair#${codeOf('link-1')}']);
    expect(says('Link copiado. Abra no outro aparelho.'), findsOneWidget);
    expect(says('Copiado'), findsOneWidget);
    expect(client.commandsOf<CommandMakeDeviceLink>(), hasLength(1));
    await hushed(tester);
  });

  testWidgets('has a code that a camera reads: the squares of the client, with white around', (tester) async {
    await open(tester);
    await add(tester);
    final rows = qrSquare('https://machine.example-tailnet.ts.net/pair#${codeOf('link-1')}')!;
    expect(tester.widget<QrCode>(code).rows, rows);
    expect(tester.getSize(code), const Size(216, 216));
    final painter = QrPainter(rows, line: null);
    final side = rows.length + 2 * qrMargin;
    expect(
      (Canvas canvas) => painter.paint(canvas, Size.square(side.toDouble())),
      paints
        ..rrect(color: const Color(0xFFFFFFFF))
        // The corner of the first of its three large squares, after the margin.
        ..rect(rect: Rect.fromLTWH(qrMargin.toDouble(), qrMargin.toDouble(), 7, 1), color: const Color(0xFF18171A)),
    );
  });

  testWidgets('has its code nowhere but on screen: not in the address, the history, nor what the device keeps', (
    tester,
  ) async {
    final logged = <String>[];
    final print = debugPrint;
    debugPrint = (message, {wrapWidth}) => logged.add('$message');
    addTearDown(() => debugPrint = print);
    await open(tester);
    await add(tester);
    final secret = codeOf('link-1');
    String elsewhere() => '${history.hash} ${history.cameFrom} ${device.kept} ${device.opened} $logged';
    expect(elsewhere(), isNot(contains(secret)));
    // Nor in what the tree says of itself, which an error report would have, but for the text on screen.
    final named = [
      for (final element in tester.allElements)
        if (element.widget is! Text && element.widget is! RichText && element.widget is! CopyBox)
          '${element.widget.key}',
    ];
    expect(named.join(), isNot(contains(secret)));
    await press(tester, find.bySemanticsLabel('Voltar aos aparelhos'));
    await arrived(tester);
    expect(isOnDevices(), isTrue);
    expect(find.textContaining(secret), findsNothing);
    await press(tester, says(RegExp('^Ver o link aberto')));
    await arrived(tester);
    await pressAnswer(tester, 'Cancelar o link');
    client.endsLink(const DeviceLinkEndingCancelled());
    await tester.pump();
    await tester.pump();
    expect(isOnDevices(), isTrue);
    expect(find.textContaining(secret), findsNothing);
    expect(elsewhere(), isNot(contains(secret)));
    debugPrint = print;
    await hushed(tester);
  });

  testWidgets('stays open while the owner goes back, and is the same one on return', (tester) async {
    await open(tester);
    await add(tester);
    await press(tester, find.bySemanticsLabel('Voltar aos aparelhos'));
    await arrived(tester);
    client.tick(1000);
    await tester.pump(const Duration(milliseconds: 250));
    expect(says('Ver o link aberto, 4:59'), findsOneWidget);
    expect(client.commandsOf<EndDeviceLink>(), isEmpty);
    await press(tester, says('Ver o link aberto, 4:59'));
    await arrived(tester);
    expect(link, findsOneWidget);
    expect(client.commandsOf<CommandMakeDeviceLink>(), hasLength(1));
  });

  testWidgets('ends when the owner cancels it, and is said to be cancelled only once the service says so', (
    tester,
  ) async {
    await open(tester);
    await add(tester);
    await pressAnswer(tester, 'Cancelar o link');
    expect(client.commandsOf<EndDeviceLink>(), hasLength(1));
    expect(link, findsOneWidget);
    expect(says('Link cancelado'), findsNothing);
    expect(find.byType(Dots), findsOneWidget);
    expect(
      tester.getSemantics(says('Cancelar o link')),
      isSemantics(isButton: true, hasEnabledState: true, isEnabled: false),
    );
    client.endsLink(const DeviceLinkEndingCancelled());
    await tester.pump();
    await tester.pump();
    await arrived(tester);
    expect(isOnDevices(), isTrue);
    expect(says('Link cancelado'), findsOneWidget);
    expect(says('Adicionar aparelho'), findsOneWidget);
    await hushed(tester);
  });

  testWidgets('stands, with its time running, when it is cancelled with no connection, and nothing is sent later', (
    tester,
  ) async {
    await open(tester);
    await add(tester);
    client.goesOffline();
    await tester.pump();
    await pressAnswer(tester, 'Cancelar o link');
    expect(says('O link não foi cancelado. O computador do FoldBots não respondeu.'), findsOneWidget);
    client.tick(2000);
    await tester.pump(const Duration(milliseconds: 250));
    expect(says('Vale por 4:58'), findsOneWidget);
    client.change((state) => state.copyWith(status: ConnectionStatus.live));
    await tester.pump();
    expect(client.commandsOf<EndDeviceLink>(), isEmpty);
    await pressAnswer(tester, 'Cancelar o link');
    expect(client.commandsOf<EndDeviceLink>(), hasLength(1));
  });

  testWidgets('counts down, tells a screen reader once at the last minute, and is over at the end', (tester) async {
    await open(tester);
    await add(tester);
    final lastMinute = find.bySemanticsLabel('Falta um minuto para o link vencer.');
    client.tick(239000);
    await tester.pump(const Duration(milliseconds: 250));
    expect(says('Vale por 1:01'), findsOneWidget);
    expect(lastMinute, findsNothing);
    client.tick(1000);
    final minute = await rebuiltBy(tester, () {});
    expect(minute, isEmpty);
    await tester.pump(const Duration(milliseconds: 250));
    expect(says('Vale por 1:00'), findsOneWidget);
    expect(lastMinute, findsOneWidget);
    client.tick(30000);
    await tester.pump(const Duration(milliseconds: 250));
    expect(says('Vale por 0:30'), findsOneWidget);
    client.tick(30000);
    await tester.pump(const Duration(milliseconds: 250));
    await tester.pump();
    expect(says('O link venceu.'), findsOneWidget);
    expect(code, findsNothing);
  });

  testWidgets('is over at the end of its time, with nobody in, and another is one press away', (tester) async {
    await open(tester);
    await add(tester);
    client.endsLink(const DeviceLinkEndingExpired());
    await tester.pump();
    await tester.pump();
    expect(says('Link vencido'), findsOneWidget);
    expect(says('Ninguém entrou com ele. Faça outro quando estiver com o aparelho na mão.'), findsOneWidget);
    expect(code, findsNothing);
    await press(tester, says('Fazer outro link'));
    expect(client.commandsOf<CommandMakeDeviceLink>(), hasLength(2));
    expect(says('Fazendo o link'), findsOneWidget);
  });

  testWidgets('says who came in by it, and that the owner knows', (tester) async {
    await open(tester);
    await add(tester);
    client.letsIn('lia', name: 'Tablet da Lia');
    await tester.pump();
    await tester.pump();
    expect(says('Tablet da Lia entrou.'), findsOneWidget);
    expect([says('Link usado'), says('agora')].map((f) => f.evaluate().length), [1, 1]);
    await pressAnswer(tester, 'Fui eu');
    await arrived(tester);
    expect(isOnDevices(), isTrue);
    expect(client.commandsOf<NoticeDevice>().single.clientId, deviceId('lia'));
    expect(says('Novo'), findsNothing);
  });

  testWidgets('leads to the device that came in when it was not the owner', (tester) async {
    await open(tester);
    await add(tester);
    client.letsIn('lia', name: 'Tablet da Lia');
    await tester.pump();
    await pressAnswer(tester, 'Não fui eu');
    await arrived(tester);
    expect(isOnDevices(), isTrue);
    final row = find.byKey(ValueKey(deviceId('lia')));
    expect(tester.widget<DeviceRow>(row).isOpen, isTrue);
    expect(find.descendant(of: row, matching: says('Remover')), findsOneWidget);
    expect(client.commandsOf<NoticeDevice>(), isEmpty);
  });

  testWidgets('says of one that was in the list that it came in again', (tester) async {
    await open(tester);
    await add(tester);
    client.endsLink(UsedLink(clientId: deviceId('kitchen')));
    await tester.pump();
    expect(says('Tablet da cozinha entrou de novo.'), findsOneWidget);
  });

  testWidgets('gives way to a newer one made elsewhere', (tester) async {
    await open(tester);
    await add(tester);
    client.endsLink(const DeviceLinkEndingReplaced());
    await tester.pump();
    await tester.pump();
    expect(says('Link trocado'), findsOneWidget);
    expect(says(RegExp(r'^\d\d:\d\d$')), findsOneWidget);
    expect(link, findsNothing);
    await press(tester, says('Deixar como está'));
    expect(isOnDevices(), isTrue);
    expect(client.commandsOf<CommandMakeDeviceLink>(), hasLength(1));
  });

  testWidgets('is over when nothing more is known of it, or another device cancelled it', (tester) async {
    for (final ending in [
      const DeviceLinkEndingCancelled(),
      const DeviceLinkEndingUnknown({'how': 'later'}),
    ]) {
      await open(tester);
      await add(tester);
      client.endsLink(ending);
      await tester.pump();
      expect(says('Link encerrado'), findsOneWidget);
      expect(says('Se um aparelho entrou com ele, está na lista.'), findsOneWidget);
      await press(tester, says('Ver os aparelhos'));
      expect(isOnDevices(), isTrue);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('is refused in words, and is tried again', (tester) async {
    await open(tester);
    await ask(tester);
    client.reject(client.idOf<CommandMakeDeviceLink>(), CommandRejectionKnown.invalid);
    await tester.pump();
    expect(says('Link não feito'), findsOneWidget);
    expect(says('O serviço não aceitou o conteúdo.'), findsOneWidget);
    await press(tester, says('Tentar de novo'));
    expect(client.commandsOf<CommandMakeDeviceLink>(), hasLength(2));
  });

  testWidgets('is not asked for by a press that ends after the owner left', (tester) async {
    for (final (says_, how) in [
      ('Tentar de novo', () => client.reject(client.idOf<CommandMakeDeviceLink>(), CommandRejectionKnown.invalid)),
      ('Fazer outro link', () => client.endsLink(const DeviceLinkEndingExpired())),
    ]) {
      await open(tester);
      if (says_ == 'Tentar de novo') {
        await ask(tester);
      } else {
        await add(tester);
      }
      how();
      await tester.pump();
      await tester.pump();
      await seenLongEnough(tester);
      final finger = await tester.startGesture(tester.getCenter(says(says_)));
      history.back();
      await finger.up();
      expect(client.commandsOf<CommandMakeDeviceLink>(), hasLength(1), reason: says_);
      await arrived(tester);
      expect(isOnDevices(), isTrue);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('is not made for one more than the space takes', (tester) async {
    await open(tester, devices: [...devicesOf('four'), ...manyDevices(28)]);
    await ask(tester);
    client.reject(client.idOf<CommandMakeDeviceLink>(), CommandRejectionKnown.tooManyDevices);
    await tester.pump();
    expect(says('Já são 32 aparelhos, o máximo.'), findsOneWidget);
    await press(tester, says('Ver os aparelhos'));
    expect(isOnDevices(), isTrue);
  });

  testWidgets('is not made with no answer, and is tried again', (tester) async {
    await open(tester);
    client.goesOffline();
    await tester.pump();
    await ask(tester);
    expect(says('Não deu para fazer o link.'), findsOneWidget);
    expect(says('O computador do FoldBots não respondeu. Veja se ele está ligado.'), findsOneWidget);
    expect(says('Tentar de novo'), findsOneWidget);
  });

  testWidgets('warns that an address of this computer opens on no other device, and points no camera at it', (
    tester,
  ) async {
    await open(tester);
    await add(tester, address: 'http://localhost:4000');
    expect(says('Este endereço só abre neste computador.'), findsOneWidget);
    expect(says('Para outro aparelho entrar, o FoldBots precisa de um endereço na sua rede.'), findsOneWidget);
    expect(says(RegExp(r'^http://localhost:4000/pair#')), findsOneWidget);
    expect(code, findsNothing);
    expect(textsIn(find.byType(PaperCard)).join(), isNot(matches(RegExp('câmera|Ela abre|Tailscale|Ou abra'))));
  });

  testWidgets('stands alone, to copy, when it is too long for a code', (tester) async {
    await open(tester);
    await add(tester, address: 'https://${'machine.' * 28}example');
    expect(says('Abra o link no outro aparelho.'), findsOneWidget);
    expect(code, findsNothing);
    expect(textsIn(find.byType(PaperCard)).join(), isNot(matches(RegExp('câmera|Ela abre|Ou abra'))));
    await press(tester, says('Copiar'));
    expect(copied, hasLength(1));
    await hushed(tester);
  });

  testWidgets('is not made by an address alone: it leads to the devices', (tester) async {
    await open(tester, at: FixedRoute.addDevice);
    await tester.pumpAndSettle();
    expect(isOnDevices(), isTrue);
    expect(client.commandsOf<CommandMakeDeviceLink>(), isEmpty);
  });

  testWidgets('is made at no press on the device back or on Escape, which lead to the devices', (tester) async {
    await open(tester);
    await add(tester);
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await arrived(tester);
    expect(isOnDevices(), isTrue);
    await press(tester, says(RegExp('^Ver o link aberto')));
    await arrived(tester);
    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(isOnDevices(), isTrue);
    expect(client.commandsOf<EndDeviceLink>(), isEmpty);
  });

  testWidgets('that ended is not shown again on return: a new one is made', (tester) async {
    await open(tester);
    await add(tester);
    client.endsLink(const DeviceLinkEndingExpired());
    await tester.pump();
    await press(tester, find.bySemanticsLabel('Voltar aos aparelhos'));
    await arrived(tester);
    await tester.pump();
    expect(client.state.link, isNull);
    await ask(tester);
    expect(says('Fazendo o link'), findsOneWidget);
    expect(client.commandsOf<CommandMakeDeviceLink>(), hasLength(2));
  });

  group('a press on what the owner did not see there', () {
    testWidgets('does not cancel a link, nor say that they know who came in by it, as either comes on screen', (
      tester,
    ) async {
      await open(tester, size: const Size(390, 1200));
      await add(tester);
      await press(tester, says('Cancelar o link'));
      expect(client.commandsOf<EndDeviceLink>(), isEmpty);
      client.letsIn('lia', name: 'Tablet da Lia');
      await tester.pump();
      await press(tester, says('Fui eu'));
      expect(client.commandsOf<NoticeDevice>(), isEmpty);
      await press(tester, says('Não fui eu'));
      expect(isOnDevices(), isFalse);
      await seenLongEnough(tester);
      await press(tester, says('Fui eu'));
      expect(client.commandsOf<NoticeDevice>(), hasLength(1));
      await hushed(tester);
    });

    testWidgets('does not say that they know a device that is called something else now', (tester) async {
      await open(tester, size: const Size(390, 1200));
      await add(tester);
      client.letsIn('lia', name: 'Tablet da Lia');
      await seenLongEnough(tester);
      client.renames(deviceId('lia'), 'Tablet da Rua');
      await tester.pump();
      await press(tester, says('Fui eu'));
      expect(client.commandsOf<NoticeDevice>(), isEmpty);
      await hushed(tester);
    });

    testWidgets('does not cancel a link by a button that moved there, and says why', (tester) async {
      await open(tester, size: const Size(390, 1200));
      await add(tester);
      await seenLongEnough(tester);
      final at = tester.getTopLeft(says('Cancelar o link'));
      client.goesOffline();
      await tester.pump();
      expect(tester.getTopLeft(says('Cancelar o link')), isNot(at));
      client.change((state) => state.copyWith(status: ConnectionStatus.live));
      await tester.pump();
      await press(tester, says('Cancelar o link'));
      expect(client.commandsOf<EndDeviceLink>(), isEmpty);
      expect(says('A tela acabou de mudar. Os botões voltam em um segundo.'), findsOneWidget);
      await tester.pump(answerGuard);
      await hushed(tester);
      await press(tester, says('Cancelar o link'));
      expect(client.commandsOf<EndDeviceLink>(), hasLength(1));
    });

    testWidgets('does not say that they know a device by a double tap on what cancels the link', (tester) async {
      await open(tester, size: const Size(390, 1200));
      await add(tester);
      await seenLongEnough(tester);
      final at = tester.getCenter(says('Cancelar o link'));
      await tester.tapAt(at);
      client.letsIn('lia', name: 'Tablet da Lia');
      await tester.pump(const Duration(milliseconds: 60));
      await tester.tapAt(at);
      await tester.tap(says('Fui eu'));
      await tester.pump();
      expect(client.commandsOf<NoticeDevice>(), isEmpty);
      await hushed(tester);
    });
  });

  testWidgets('an event that the page does not show rebuilds nothing of it', (tester) async {
    await open(tester);
    await add(tester);
    final rebuilt = await rebuiltBy(tester, () {
      client
        ..change((state) => state.copyWith(spaceFull: (false,)))
        ..seesAgain(deviceId('kitchen'));
    });
    expect(rebuilt, isEmpty);
  });

  testWidgets('a second that goes by rebuilds the time, and not the code', (tester) async {
    await open(tester);
    await add(tester);
    client.tick(1000);
    final rebuilt = <Element>[];
    debugOnRebuildDirtyWidget = (element, _) => rebuilt.add(element);
    await tester.pump(const Duration(milliseconds: 250));
    debugOnRebuildDirtyWidget = null;
    expect(rebuilt, isNotEmpty);
    expect(rebuilt.where((element) => element.widget is Press || element.widget is QrCode), isEmpty);
  });

  testWidgets('ends when the owner went back before the page was there', (tester) async {
    await open(tester);
    await tester.tap(says('Adicionar aparelho'));
    // In the same frame: the page is not built, as when its part of the build is still on its way.
    history.back();
    await tester.pump();
    expect(isOnDevices(), isTrue);
    client.makesLink();
    await tester.pump();
    expect(client.state.link, isNull);
    expect(client.commandsOf<EndDeviceLink>().single.linkId, const DeviceLinkId('link-1'));
  });

  for (final (name, size) in [('phone', phone), ('halves', halves), ('side', side), ('three', three)]) {
    for (final scale in [1.0, 2.0]) {
      testWidgets('no word is broken at $name with text of ${scale}x', (tester) async {
        await open(tester, size: size, textScale: scale);
        await add(tester);
        for (final paragraph in tester.renderObjectList<RenderParagraph>(find.byType(RichText))) {
          // The address is on one line, and ends where its box does.
          if (paragraph.maxLines == 1) continue;
          final widestWord = paragraph.getMinIntrinsicWidth(double.infinity);
          expect(paragraph.size.width, greaterThanOrEqualTo(widestWord - 0.5), reason: paragraph.text.toPlainText());
        }
      });
      testWidgets('nothing is cut at $name with text of ${scale}x', (tester) async {
        await open(tester, size: size, textScale: scale);
        await ask(tester);
        for (final change in [
          client.makesLink,
          () => client.letsIn('lia', name: 'Celular reserva da equipe de montagem'),
        ]) {
          change();
          await tester.pump();
          await tester.pump();
          expect(tester.takeException(), isNull);
          for (final each in find.byType(Text).evaluate()) {
            final box = each.renderObject! as RenderBox;
            final at = box.localToGlobal(Offset.zero);
            expect(at.dx, greaterThanOrEqualTo(0), reason: '$each');
            expect(at.dx + box.size.width, lessThanOrEqualTo(size.width + 0.5), reason: '$each');
          }
        }
      });
    }
  }
}

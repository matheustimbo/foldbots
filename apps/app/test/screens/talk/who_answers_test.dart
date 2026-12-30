import 'package:app/store/answerers.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import '../../app_kit.dart';
import '../bots_kit.dart' show button, isOff, onScreen, plain, sees, seesNot;
import 'talk_kit.dart'
    show
        Watcher,
        composerField,
        goTo,
        inField,
        press,
        question,
        reads,
        send,
        steady,
        summaryAs,
        t,
        wonders,
        write,
        writeAndSend;

/// The faces in the field of a channel: who answers what the owner writes there.
void main() {
  setUpAll(loadFonts);
  const entrega = ['Pipa', 'Tomé', 'Íris'];
  const eight = ['Pipa', 'Tomé', 'Íris', 'Vega', 'Duna', 'Sol', 'Kiko', 'Oto'];
  const here = ChannelId('entrega');

  FakeClient lab({List<String> members = entrega, int? version}) {
    final state = space(
      [for (final name in eight) bot(name, job: 'Faz $name')],
      channels: [
        channel('entrega', 'entrega', members),
        channel('outro', 'outro', ['Pipa', 'Tomé']),
      ],
    ).copyWith(histories: {here: History(const [], hasOlder: false)});
    return FakeClient(version == null ? state : state.copyWith(serviceVersion: (version,)));
  }

  Future<void> open(
    WidgetTester tester,
    FakeClient client, {
    TestDevice? device,
    Size size = phone,
    double textScale = 1,
    String at = '#/c/entrega',
  }) => showApp(tester, client: client, device: device, size: size, textScale: textScale, at: at);

  Finder face(String name) => button('$name, Faz $name');
  bool isChosen(WidgetTester tester, String name) => tester.widget<Press>(face(name)).selected!;
  Future<void> tap(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await tester.pumpAndSettle();
  }

  List<BotId>? lastTo(FakeClient client) => client.commandsOf<PostMessage>().last.to;
  void membersAre(FakeClient client, List<String> names) =>
      client.event(ChannelChanged(channel: channel('entrega', 'entrega', names)));
  String placeholder(WidgetTester tester) => plain(onScreen(tester));

  testWidgets('with nobody chosen all of them answer, and the field says it', (tester) async {
    final client = lab();
    await open(tester, client);
    sees(tester, 'Todos respondem');
    expect([for (final name in entrega) isChosen(tester, name)], [false, false, false]);
    await writeAndSend(tester, 'Oi');
    expect(lastTo(client), isNull);
    seesNot(tester, 'Para Pipa');
  });

  testWidgets('a tap on a face chooses, another undoes, and the choice stays after sending', (tester) async {
    final client = lab();
    await open(tester, client);
    await tap(tester, face('Tomé'));
    sees(tester, 'Só Tomé');
    sees(tester, 'Os outros 2 não respondem');
    expect(placeholder(tester), contains('Mensagem para Tomé'));
    // As the channel has them, and not as they were chosen.
    await tap(tester, face('Pipa'));
    sees(tester, 'Só Pipa e Tomé');
    sees(tester, 'Íris não responde');
    await writeAndSend(tester, 'Falta alguma coisa?');
    expect(lastTo(client), [botNamed('Pipa'), botNamed('Tomé')]);
    sees(tester, 'Para Pipa e Tomé');
    sees(tester, 'Só Pipa e Tomé');
    await tap(tester, face('Pipa'));
    await writeAndSend(tester, 'E agora?');
    expect(lastTo(client), [botNamed('Tomé')]);
    await tap(tester, face('Tomé'));
    sees(tester, 'Todos respondem');
  });

  testWidgets('one button goes back to all, and so does choosing every one', (tester) async {
    final client = lab();
    await open(tester, client);
    await tap(tester, face('Tomé'));
    await tap(tester, button('Só Tomé. Os outros 2 não respondem. Voltar para todos'));
    sees(tester, 'Todos respondem');
    for (final name in entrega) {
      await tap(tester, face(name));
    }
    sees(tester, 'Todos respondem');
    expect(isChosen(tester, 'Pipa'), isFalse);
    await writeAndSend(tester, 'Oi');
    expect(lastTo(client), isNull);
  });

  testWidgets('is kept for each channel, on this device, also when the app opens again', (tester) async {
    final device = TestDevice();
    final client = lab();
    await open(tester, client, device: device);
    await tap(tester, face('Tomé'));
    await goTo(tester, 'outro');
    sees(tester, 'Todos respondem');
    await goTo(tester, 'entrega');
    sees(tester, 'Só Tomé');
    await tester.pumpWidget(const SizedBox());
    final again = lab();
    await open(tester, again, device: TestDevice(device.kept));
    sees(tester, 'Só Tomé');
    await writeAndSend(tester, 'Oi');
    expect(lastTo(again), [botNamed('Tomé')]);
  });

  testWidgets('what another program left where the choice is kept does not stop the app', (tester) async {
    for (final broken in ['{', '[]', '{"entrega": 3, "outro": [1, "bot-Pipa"]}']) {
      await open(tester, lab(), device: TestDevice({Answerers.choiceKey: broken, Answerers.sentKey: broken}));
      sees(tester, 'Todos respondem');
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('a bot that leaves the channel leaves the choice', (tester) async {
    final client = lab();
    await open(tester, client);
    await tap(tester, face('Pipa'));
    await tap(tester, face('Tomé'));
    membersAre(client, ['Pipa', 'Íris', 'Vega']);
    await tester.pumpAndSettle();
    sees(tester, 'Só Pipa');
    await writeAndSend(tester, 'Oi');
    expect(lastTo(client), [botNamed('Pipa')]);
  });

  for (final left in [
    ['Íris', 'Vega'],
    ['Íris'],
  ]) {
    testWidgets('with none of the chosen left it says so, and sends to nobody: $left', (tester) async {
      final client = lab();
      await open(tester, client);
      await tap(tester, face('Tomé'));
      membersAre(client, left);
      await tester.pumpAndSettle();
      sees(tester, 'Quem você escolheu saiu do canal');
      await writeAndSend(tester, 'Só para ele');
      expect(client.commandsOf<PostMessage>(), isEmpty);
      expect(inField(tester), 'Só para ele');
      sees(tester, 'Nada foi enviado.');
      await tap(tester, button(RegExp('.*Voltar para todos')));
      await send(tester);
      expect(client.commandsOf<PostMessage>().single.to, isNull);
    });
  }

  group('while the field answers a question', () {
    final asks = wonders([question('Qual cor?')], bot: 'bot-Pipa', channel: 'entrega');

    /// Only Tomé was chosen, Pipa asks, and the owner writes the answer.
    Future<FakeClient> answering(WidgetTester tester) async {
      final client = lab()..change((state) => state.copyWith(requests: [summaryAs(asks)]));
      final device = TestDevice({Answerers.choiceKey: '{"entrega":["bot-Tomé"]}'});
      await open(tester, client, device: device);
      await reads(tester, client, asks);
      await steady(tester);
      await write(tester, 'Azul');
      seesNot(tester, 'Só Tomé');
      sees(tester, 'Qual cor?');
      return client;
    }

    void withdraws(FakeClient client) => client.event(
      BotRequestResolved(requestId: asks.requestId, channelId: here, resolution: const ResolutionWithdrawn()),
    );

    testWidgets('that is gone, it says again who gets the text as a message', (tester) async {
      final client = await answering(tester);
      withdraws(client);
      await steady(tester);
      sees(tester, 'Só Tomé');
      await send(tester);
      sees(tester, 'Só Tomé');
      await steady(tester);
      await press(tester, t.conversation.sendAsMessage);
      expect(lastTo(client), [botNamed('Tomé')]);
      await tester.pump(const Duration(seconds: 4));
    });

    testWidgets('that is gone, with none of the chosen left, the faces are there to choose from', (tester) async {
      final client = await answering(tester);
      withdraws(client);
      membersAre(client, ['Pipa', 'Íris']);
      await steady(tester);
      sees(tester, 'Quem você escolheu saiu do canal');
      await send(tester);
      await steady(tester);
      await press(tester, t.conversation.sendAsMessage);
      expect(client.commandsOf<PostMessage>(), isEmpty);
      await tap(tester, face('Íris'));
      await press(tester, t.conversation.sendAsMessage);
      expect(lastTo(client), [botNamed('Íris')]);
      await tester.pump(const Duration(seconds: 4));
    });
  });

  group('another window of this device', () {
    for (final (name, first, kept, says, to) in [
      ('chose', null, '{"entrega":["bot-Tomé"]}', 'Só Tomé', [botNamed('Tomé')]),
      ('chose another', 'Pipa', '{"entrega":["bot-Tomé"]}', 'Só Tomé', [botNamed('Tomé')]),
      ('went back to all', 'Tomé', null, 'Todos respondem', null),
    ]) {
      testWidgets('$name: the message waits until the owner saw it', (tester) async {
        final client = lab();
        final device = TestDevice();
        await open(tester, client, device: device);
        if (first != null) await tap(tester, face(first));
        kept == null ? device.forget(Answerers.choiceKey) : device.keep(Answerers.choiceKey, kept);
        await writeAndSend(tester, 'Oi');
        expect(client.commandsOf<PostMessage>(), isEmpty);
        expect(inField(tester), 'Oi');
        sees(tester, says);
        sees(tester, 'Nada foi enviado. Outra janela mudou quem responde aqui.');
        await send(tester);
        expect(lastTo(client), to);
      });
    }

    testWidgets('chose in another channel: the message goes', (tester) async {
      final client = lab();
      final device = TestDevice();
      await open(tester, client, device: device);
      device.keep(Answerers.choiceKey, '{"outro":["bot-Tomé"]}');
      await writeAndSend(tester, 'Oi');
      expect(client.commandsOf<PostMessage>(), hasLength(1));
      // And a choice made here leaves that one as it is.
      await tap(tester, face('Pipa'));
      expect(device.kept[Answerers.choiceKey], contains('outro'));
    });

    testWidgets('did nothing, and the device refuses to keep: the choice made here stands', (tester) async {
      final client = lab();
      await open(tester, client, device: _Refuses());
      await tap(tester, face('Tomé'));
      await writeAndSend(tester, 'Oi');
      expect(lastTo(client), [botNamed('Tomé')]);
    });
  });

  testWidgets('a choice stays one when the others left, until the owner takes it back', (tester) async {
    final client = lab();
    await open(tester, client);
    await tap(tester, face('Pipa'));
    await tap(tester, face('Tomé'));
    membersAre(client, ['Pipa', 'Tomé']);
    await tester.pumpAndSettle();
    sees(tester, 'Só Pipa e Tomé');
    seesNot(tester, 'Os outros 0');
    await writeAndSend(tester, 'Oi');
    expect(lastTo(client), [botNamed('Pipa'), botNamed('Tomé')]);
    membersAre(client, ['Pipa', 'Tomé', 'Vega']);
    await tester.pumpAndSettle();
    sees(tester, 'Vega não responde');
  });

  testWidgets('a choice stays one in a channel that is left with that bot alone', (tester) async {
    final client = lab();
    await open(tester, client);
    await tap(tester, face('Tomé'));
    membersAre(client, ['Tomé']);
    await tester.pumpAndSettle();
    sees(tester, 'Só Tomé');
    await writeAndSend(tester, 'Oi');
    expect(lastTo(client), [botNamed('Tomé')]);
    // With the keyboard, which has where to go when the line does. The button for a picture is between the two.
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    seesNot(tester, 'Só Tomé');
    seesNot(tester, 'Todos respondem');
    expect(FocusManager.instance.primaryFocus!.context!.findAncestorWidgetOfExactType<EditableText>(), isNotNull);
    await writeAndSend(tester, 'E agora?');
    expect(lastTo(client), isNull);
  });

  testWidgets('what waits to be sent keeps the choice it was written with', (tester) async {
    final client = lab();
    await open(tester, client);
    await tap(tester, face('Tomé'));
    await writeAndSend(tester, 'Oi');
    client.reject(client.idOf<PostMessage>(), CommandRejectionKnown.spaceFull);
    await tester.pumpAndSettle();
    await tap(tester, face('Tomé'));
    await tap(tester, face('Íris'));
    sees(tester, 'Para Tomé');
    await tester.tap(button('Tentar de novo'));
    await tester.pumpAndSettle();
    expect(lastTo(client), [botNamed('Tomé')]);
  });

  testWidgets('the message that the service took says for whom it was, also when the app opens again', (tester) async {
    final device = TestDevice();
    final client = lab();
    await open(tester, client, device: device);
    await tap(tester, face('Tomé'));
    await writeAndSend(tester, 'Falta alguma coisa?');
    final id = client.idOf<PostMessage>();
    Message taken() => Message(
      messageId: const MessageId('taken'),
      channelId: here,
      author: const PersonAuthor(personId: owner),
      sentAt: minutesBefore(1),
      text: 'Falta alguma coisa?',
      attachments: const [],
      state: MessageStateKnown.complete,
      commandId: id,
    );
    client.accept(id);
    client.event(MessageCreated(message: taken()));
    await tester.pumpAndSettle();
    expect(client.state.outgoing, isEmpty);
    sees(tester, 'Para Tomé');
    await tester.pumpWidget(const SizedBox());

    final again = lab();
    await open(tester, again, device: TestDevice(device.kept));
    again.event(MessageCreated(message: taken()));
    await tester.pumpAndSettle();
    sees(tester, 'Para Tomé');
  });

  testWidgets('only the chosen see the owner type, and take the message', (tester) async {
    final client = lab();
    await open(tester, client);
    await tap(tester, face('Tomé'));
    final (tome, pipa) = (Watcher(tester, botNamed('Tomé')), Watcher(tester, botNamed('Pipa')));
    await write(tester, 'Oi');
    expect((tome.typing, pipa.typing), (true, false));
    await send(tester);
    client.accept(client.idOf<PostMessage>());
    await tester.pumpAndSettle();
    expect(tome.played, contains(FoldieReaction.received));
    expect(pipa.played, isEmpty);
    await tester.pump(const Duration(seconds: 4));
  });

  testWidgets('more than four on a phone are chosen by name in what the line opens', (tester) async {
    final client = lab(members: eight);
    await open(tester, client);
    final opens = button('Escolher quem responde');
    expect(face('Kiko'), findsNothing);
    await tap(tester, opens);
    expect(tester.widget<Press>(opens).expanded, isTrue);
    await tap(tester, face('Kiko'));
    await tap(tester, face('Pipa'));
    await tap(tester, face('Oto'));
    sees(tester, 'Só Pipa, Kiko e mais 1');
    sees(tester, 'Os outros 5 não respondem');
    expect(placeholder(tester), contains('Mensagem para Pipa, Kiko e mais 1'));
    // The device's back closes what opened, and leaves the conversation where it is.
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    expect(face('Kiko'), findsNothing);
    sees(tester, 'Só Pipa');
    await tap(tester, opens);
    await writeAndSend(tester, 'Oi');
    expect(face('Kiko'), findsNothing);
    expect(lastTo(client), [botNamed('Pipa'), botNamed('Kiko'), botNamed('Oto')]);
    sees(tester, 'Para Pipa, Kiko e Oto');
  });

  testWidgets('all of it is done with the keyboard, which is never left nowhere', (tester) async {
    await open(tester, lab(), size: side);
    await tap(tester, composerField);
    for (var steps = 0; steps < 6 && !isChosen(tester, 'Pipa'); steps++) {
      await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
      if (isChosen(tester, 'Íris')) await tester.sendKeyEvent(LogicalKeyboardKey.space);
      if (isChosen(tester, 'Tomé')) await tester.sendKeyEvent(LogicalKeyboardKey.space);
      await tester.pumpAndSettle();
    }
    sees(tester, 'Só Pipa');
    await tester.sendKeyDownEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.tab);
    await tester.sendKeyUpEvent(LogicalKeyboardKey.shiftLeft);
    await tester.sendKeyEvent(LogicalKeyboardKey.enter);
    await tester.pumpAndSettle();
    sees(tester, 'Todos respondem');
    final focused = FocusManager.instance.primaryFocus!.context!;
    expect(focused.findAncestorWidgetOfExactType<Press>()?.label, 'Pipa, Faz Pipa');
  });

  testWidgets('is not there where there is nobody to choose, nor for a service that sends to all', (tester) async {
    await open(tester, lab(), at: '#/c/${talkWith('Pipa').value}');
    seesNot(tester, 'Todos respondem');
    await tester.pumpWidget(const SizedBox());
    await open(tester, lab(members: ['Pipa']));
    seesNot(tester, 'Todos respondem');
    await tester.pumpWidget(const SizedBox());
    await open(tester, lab(version: 4));
    seesNot(tester, 'Todos respondem');
  });

  testWidgets('the choice of a channel that was removed is gone once a conversation opens', (tester) async {
    final device = TestDevice();
    final client = lab();
    await open(tester, client, device: device);
    await tap(tester, face('Tomé'));
    await goTo(tester, null);
    client.event(const ChannelRemoved(channelId: here));
    await tester.pumpAndSettle();
    await goTo(tester, 'outro');
    expect(device.kept[Answerers.choiceKey] ?? '', isNot(contains('entrega')));
  });

  for (final (size, scale) in [(phone, 1.0), (phone, 2.0), (const Size(320, 640), 2.0), (side, 1.0), (three, 2.0)]) {
    testWidgets('fits at ${size.width.round()} with the text at $scale', (tester) async {
      final client = lab(members: eight);
      await open(tester, client, size: size, textScale: scale);
      expect(tester.takeException(), isNull);
      final opens = button('Escolher quem responde');
      if (opens.evaluate().isNotEmpty) await tap(tester, opens);
      await tap(tester, face('Pipa'));
      await tap(tester, face('Tomé'));
      expect(tester.takeException(), isNull);
      sees(tester, 'Só Pipa e Tomé');
      for (final name in ['Pipa', 'Tomé']) {
        final Size(:width, :height) = tester.getSize(face(name));
        expect(width >= 40 && height >= 44, isTrue, reason: '$name is $width × $height');
      }
      expect(isOff(tester, 'Pipa, Faz Pipa'), isFalse);
    });
  }
}

/// A browser that stores nothing: what is kept goes with the page.
final class _Refuses extends TestDevice {
  @override
  String? stored(String key) => null;
}

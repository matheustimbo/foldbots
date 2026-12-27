import 'package:app/screens/talk/announcer.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/message_row.dart';
import 'package:app/screens/talk/talk_log.dart';
import 'package:app/ui/avatar.dart';
import 'package:app/ui/bot_text.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import 'talk_kit.dart';

// `ui.test.tsx`, "conversation" and "bot faces".

const _bento = BotId('bento');

Message says(
  String id,
  String text, {
  Author? by,
  MessageState state = MessageStateKnown.complete,
  FailureReason? why,
  int at = 1,
}) => Message(
  messageId: MessageId(id),
  channelId: talkId,
  author: by ?? const BotAuthor(botId: _bento),
  sentAt: sampleTime(at),
  text: text,
  attachments: const [],
  state: state,
  failure: why,
);

void main() {
  setUpAll(loadFonts);

  Future<void> hearsOf(WidgetTester tester, FakeClient client, Message message) async {
    client.event(MessageCreated(message: message));
    await tester.pumpAndSettle();
  }

  double top(WidgetTester tester, String words) => tester.getTopLeft(inLog(words)).dy;
  String? aloud(WidgetTester tester) => tester.widget<TalkLogView>(find.byType(TalkLogView)).talk.announcer.value;
  Future<void> quiet(WidgetTester tester) => tester.pump(announceQuiet + const Duration(milliseconds: 50));

  testWidgets('shows messages in the order they arrive, not of their times', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    await hearsOf(tester, client, says('m2', 'Relógio atrasado', at: -900000));
    expect(top(tester, 'Relógio atrasado'), greaterThan(top(tester, 'O que vamos fazer')));
  });

  testWidgets('shows a message whose day does not exist, which the contract lets through', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    final odd = says('m2', 'Dia estranho').toJson()..['sentAt'] = '2026-02-30T10:00:00Z';
    await hearsOf(tester, client, Message.fromJson(odd));
    expect(inLog('Dia estranho'), findsOneWidget);
  });

  testWidgets("shows only the owner's own words as the owner's", (tester) async {
    final client = bento(
      others: [aBot('coral', name: 'Coral')],
      messages: [
        says('1', 'De outra pessoa', by: const PersonAuthor(personId: PersonId('someone'))),
        says('2', 'Do Coral', by: const BotAuthor(botId: BotId('coral'))),
        says('3', 'De um tipo novo', by: const AuthorUnknown({'kind': 'robot'})),
        says('5', 'De uma rotina', by: const RoutineAuthor(routineId: RoutineId('routine_1'))),
        says('4', 'Do dono', by: const PersonAuthor(personId: sampleOwner)),
      ],
    );
    await openTalk(tester, client);
    expect(ownBalloons(tester), ['Do dono']);
    for (final (text, author) in [
      ('De outra pessoa', 'Outra pessoa'),
      ('Do Coral', 'Coral'),
      ('De um tipo novo', 'Autor desconhecido'),
      ('De uma rotina', 'Autor desconhecido'),
    ]) {
      final message = find.ancestor(of: inLog(text), matching: find.byType(MessageView));
      expect(texts(tester, message).first, author);
    }
  });

  testWidgets('reads a message out once, when the service says it is finished', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    await hearsOf(tester, client, says('s', '', state: MessageStateKnown.writing));
    expect(hears(tester, t.conversation.writing), isNotNull);
    var offset = 0;
    for (final text in ['Um ', 'dois ', 'três.']) {
      client.event(MessageAppended(messageId: const MessageId('s'), channelId: talkId, offset: offset, text: text));
      offset += text.length;
      await tester.pump();
    }
    expect(inLog('Um dois três.'), findsOneWidget);
    await quiet(tester);
    expect(aloud(tester), isNull);
    client.event(MessageFinished(messageId: const MessageId('s'), channelId: talkId, length: offset));
    await quiet(tester);
    expect(aloud(tester), 'Bento: Um dois três.');
    expect(hears(tester, 'Bento: Um dois três.')?.flagsCollection.isLiveRegion, isTrue);
  });

  testWidgets('shows what a bot formatted without its marks while it comes, and reads it out the same way', (
    tester,
  ) async {
    final client = bento();
    await openTalk(tester, client);
    await hearsOf(tester, client, says('s', '', state: MessageStateKnown.writing));
    var offset = 0;
    for (final (text, seen) in [
      ('**', null),
      ('Pron', 'Pron'),
      ('to*', 'Pronto'),
      ('*:\n-', 'Pronto:'),
      (' um', 'um'),
    ]) {
      client.event(MessageAppended(messageId: const MessageId('s'), channelId: talkId, offset: offset, text: text));
      offset += text.length;
      await tester.pump();
      final shown = find.byType(MessageText).evaluate().length;
      expect(shown, seen == null ? 1 : 2);
      if (seen != null) {
        expect(texts(tester, find.byType(MessageText).first).join(' '), allOf(contains(seen), isNot(contains('*'))));
      }
    }
    client.event(MessageFinished(messageId: const MessageId('s'), channelId: talkId, length: offset));
    await quiet(tester);
    expect(aloud(tester), 'Bento: Pronto:\num');
  });

  testWidgets('shows the marks the owner typed, and formats only what a bot wrote', (tester) async {
    await openTalk(
      tester,
      bento(
        messages: [
          says('1', '**dono** `x`', by: const PersonAuthor(personId: sampleOwner)),
          says('2', '**bot**', state: MessageStateKnown.failed, why: FailureReasonKnown.silent),
        ],
      ),
    );
    expect(ownBalloons(tester), ['**dono** `x`']);
    final text = texts(tester, find.byType(MessageText)).join(' ');
    expect(text, allOf(contains('bot'), isNot(contains('*'))));
    // What the app says of the message is not part of what the bot wrote.
    expect(text, isNot(contains('Parou')));
    expect(
      saysOnScreen(tester, 'Parou antes de terminar esta mensagem. O bot ficou tempo demais sem escrever.'),
      isTrue,
    );
  });

  testWidgets('reads a new request out at once, however many messages keep coming, and none that was there', (
    tester,
  ) async {
    final client = bento(requests: [push(id: 'there')]);
    await openTalk(tester, client);
    await quiet(tester);
    expect(aloud(tester), isNull);
    await hearsOf(tester, client, says('a', 'Mais uma.'));
    client.event(BotRequestOpened(request: summaryAs(push())));
    for (var i = 0; i < 3; i++) {
      client.event(MessageCreated(message: says('b$i', 'Mais uma.')));
      await tester.pump(announceQuiet ~/ 5);
    }
    expect(aloud(tester), 'Pedido de Bento. Bento diz: Posso enviar a correção de HEIC?');
    // The message that came meanwhile is still read, when they stop.
    await quiet(tester);
    expect(aloud(tester), 'Bento: Mais uma.');
  });

  for (final (reason, why) in <(FailureReason, String)>[
    (FailureReasonKnown.stopped, ' O bot parou de trabalhar.'),
    (FailureReasonKnown.spaceFull, ' O espaço está cheio.'),
    (FailureReasonKnown.tooLong, ' A mensagem passou do tamanho que o serviço aceita.'),
    (FailureReasonKnown.unreadable, ' O serviço não conseguiu ler o que o bot escreveu.'),
    (FailureReasonKnown.silent, ' O bot ficou tempo demais sem escrever.'),
    (FailureReasonKnown.serviceRestarted, ' O serviço parou e começou de novo.'),
    (const FailureReasonUnknown('tired'), ''),
  ]) {
    testWidgets('says why a message stopped, and keeps what was written: ${reason.toJson()}', (tester) async {
      final client = bento();
      await openTalk(tester, client);
      await hearsOf(tester, client, says('h', 'Pela metade', state: MessageStateKnown.writing));
      client.event(MessageFailed(messageId: const MessageId('h'), channelId: talkId, length: 11, reason: reason));
      await tester.pumpAndSettle();
      expect(texts(tester), contains('Parou antes de terminar esta mensagem.$why'));
      expect(inLog('Pela metade'), findsOneWidget);
    });
  }

  testWidgets('says the space is full for as long as it is, in the conversation', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    final said = find.descendant(of: find.byType(TalkLogView), matching: find.text(t.app.spaceFull));
    expect(said, findsNothing);
    client.event(const SpaceFullChanged(full: true));
    await tester.pumpAndSettle();
    expect(said, findsOneWidget);
    client.event(const SpaceFullChanged(full: false));
    await tester.pumpAndSettle();
    expect(said, findsNothing);
  });

  testWidgets('sends nothing the contract calls blank, a next line included', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    await writeAndSend(tester, ' \u0085\u3000\uFEFF');
    expect(isOffered(tester, 'Enviar mensagem'), isFalse);
    expect(postedIn(client), isEmpty);
    await write(tester, '\u200B'); // it draws nothing, and is not blank
    expect(isOffered(tester, 'Enviar mensagem'), isTrue);
  });

  testWidgets("shows the owner's message at once, and once the service has it, only once", (tester) async {
    final client = bento();
    await openTalk(tester, client);
    await writeAndSend(tester, 'Pode seguir');
    expect(ownBalloons(tester), ['Pode seguir']);
    expect(find.text(t.conversation.sending), findsOneWidget);
    final id = client.idOf<PostMessage>();
    client.accept(id);
    final own = says('m9', 'Pode seguir', by: const PersonAuthor(personId: sampleOwner)).toJson()
      ..['commandId'] = id.value;
    await hearsOf(tester, client, Message.fromJson(own));
    expect(ownBalloons(tester), ['Pode seguir']);
    expect(find.text(t.conversation.sending), findsNothing);
  });

  testWidgets('writes a second message while the bot works, and it goes', (tester) async {
    final client = bento(
      activity: BotActivityKnown.working,
      messages: [says('w', 'Estou', state: MessageStateKnown.writing)],
    );
    await openTalk(tester, client);
    await writeAndSend(tester, 'Primeiro isto');
    expect(isInField(tester), isTrue);
    await writeAndSend(tester, 'E depois isto');
    expect(postedIn(client), ['Primeiro isto', 'E depois isto']);
    expect(ownBalloons(tester), ['Primeiro isto', 'E depois isto']);
  });

  testWidgets('shows a refused message as not sent, and offers to send again only what a busy service did not take', (
    tester,
  ) async {
    final client = bento();
    await openTalk(tester, client);
    await writeAndSend(tester, 'Texto recusado');
    client.reject(client.idOf<PostMessage>(), CommandRejectionKnown.invalid);
    await tester.pumpAndSettle();
    expect(find.text('Não enviada. O serviço não aceitou o conteúdo.'), findsOneWidget);
    expect(tester.widget<OwnBalloon>(find.byType(OwnBalloon)).isFailed, isTrue);
    expect(find.text('Tentar de novo'), findsNothing);
  });

  testWidgets('keeps what the owner wrote when the space is full, and sends it once there is room', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    await writeAndSend(tester, 'Guarde isto');
    client.reject(client.idOf<PostMessage>(), CommandRejectionKnown.spaceFull);
    await tester.pumpAndSettle();
    expect(saysOnScreen(tester, 'Não enviada. O espaço está cheio. O texto continua aqui'), isTrue);
    expect(ownBalloons(tester), ['Guarde isto']);
    await press(tester, 'Tentar de novo');
    expect(client.sentCommands.where((sent) => sent.command is PostMessage).length, 2);
    expect(find.text(t.conversation.sending), findsOneWidget);
  });

  testWidgets('keeps in the field what a paused bot with too many waiting cannot take', (tester) async {
    final client = bento();
    client.change(
      (state) => state.copyWith(
        bots: [for (final bot in state.bots) Bot.fromJson(bot.toJson()..['paused'] = true)],
        waitingFull: {const ChannelId('c1')},
      ),
    );
    await openTalk(tester, client);
    await writeAndSend(tester, 'Guarde isto');
    expect(postedIn(client), isEmpty);
    expect(inField(tester), 'Guarde isto');
    expect(saysOnScreen(tester, t.held.notSent), isTrue);
  });

  testWidgets('tells the owner when a text went as several messages, until they write again', (tester) async {
    final client = bento();
    await openTalk(tester, client);
    await writeAndSend(tester, 'a' * (textMax + 1));
    expect(find.widgetWithText(ComposerNote, t.conversation.split(2)), findsOneWidget);
    expect(postedIn(client), hasLength(2));
    await write(tester, 'b');
    expect(find.text(t.conversation.split(2)), findsNothing);
  });

  testWidgets('reads older messages when asked, and says when there are no more', (tester) async {
    final client = bento()
      ..change(
        (state) => state.copyWith(
          histories: {
            talkId: History([says('5', 'Cinco')], hasOlder: true),
          },
        ),
      );
    await openTalk(tester, client);
    await press(tester, 'Ver mensagens anteriores');
    final read = client.commandsOf<ReadMessages>().last;
    expect(read.before, const MessageId('5'));
    client.reply(
      client.idOf<ReadMessages>(),
      MessagesRead(position: BigInt.zero, channelId: talkId, messages: [says('4', 'Quatro')], hasOlder: false),
    );
    await tester.pumpAndSettle();
    expect(inLog('Quatro'), findsOneWidget);
    expect(find.text('Ver mensagens anteriores'), findsNothing);
  });

  testWidgets('says why the messages did not come, and reads them when asked', (tester) async {
    final client = bento()
      ..change(
        (state) =>
            state.copyWith(histories: {}, pageRefusals: {talkId: const Rejected(CommandRejectionKnown.notFound)}),
      );
    await openTalk(tester, client);
    expect(find.text('As mensagens não vieram. O serviço não encontrou o destino.'), findsOneWidget);
    final asked = client.commandsOf<ReadMessages>().length;
    await press(tester, 'Tentar de novo');
    expect(client.commandsOf<ReadMessages>(), hasLength(asked + 1));
  });

  testWidgets('marks read up to the newest whole message, and not one still being written', (tester) async {
    final client =
        bento(
          messages: [
            says('m1', 'Inteira'),
            says('m2', 'Pela metade', state: MessageStateKnown.writing),
          ],
        )..change(
          (state) => state.copyWith(
            channels: [
              aChannel('c1', bots: ['bento'], unread: 2),
            ],
          ),
        );
    await openTalk(tester, client);
    expect([for (final read in client.commandsOf<MarkRead>()) read.upTo.value], ['m1']);
  });

  testWidgets('no conversation that is not open is read, or marked read', (tester) async {
    final client = bento()
      ..change(
        (state) => state.copyWith(
          channels: [
            aChannel('c1', bots: ['bento'], unread: 2),
          ],
        ),
      );
    await showApp(tester, client: client);
    expect(client.commandsOf<MarkRead>(), isEmpty);
    expect(client.commandsOf<ReadMessages>(), isEmpty);
  });

  testWidgets('says that nothing was said yet', (tester) async {
    await openTalk(tester, bento(messages: const []));
    expect(find.text(t.conversation.empty), findsOneWidget);
  });

  testWidgets('an empty channel shows who hears what is written in it', (tester) async {
    final client = bento(
      channels: [
        aChannel('team', name: 'Equipe', bots: ['bento']),
      ],
    );
    client.change(
      (state) => state.copyWith(
        spaces: const [Space(spaceId: SpaceId('space-1'), name: 'Oficina')],
      ),
    );
    await openTalk(tester, client, at: '#/c/team');
    expect(saysOnScreen(tester, t.channelPage.reads('Bento', 1)), isTrue);
  });

  group('bot faces', () {
    testWidgets('names an activity it does not know as an activity, never as idle', (tester) async {
      await openTalk(tester, bento(activity: const BotActivityUnknown('dancing')));
      expect(hears(tester, 'Em atividade'), isNotNull);
    });

    testWidgets(
      'shows a bot at the top only of its own conversation, and beside each of its lines in a channel, small',
      (tester) async {
        final line = aMessage('t1', channel: 'team', bot: 'bento', text: 'Vou combinar.');
        final client =
            bento(
              channels: [
                aChannel('team', name: 'Equipe', bots: ['bento']),
              ],
            )..change(
              (state) => state.copyWith(
                histories: {
                  ...state.histories,
                  const ChannelId('team'): History([line], hasOlder: false),
                },
              ),
            );
        await openTalk(tester, client);
        final inTheLog = find.descendant(of: find.byType(TalkLogView), matching: find.byType(Avatar));
        expect(find.byType(Avatar), findsOneWidget);
        expect(inTheLog, findsNothing);
        await goTo(tester, 'team');
        expect(tester.getSize(inTheLog), const Size.square(36));
      },
    );

    testWidgets('follows what the owner types to the bot', (tester) async {
      await openTalk(tester, bento());
      final face = Watcher(tester, _bento);
      await write(tester, 'ENVIA AGORA');
      expect(face.typing, isTrue);
      expect(face.played, [FoldieReaction.allCaps]);
      await write(tester, '');
      expect(face.played.last, FoldieReaction.erasedAll);
      expect(face.typing, isFalse);
      await write(tester, 'x' * 181);
      expect(face.played.last, FoldieReaction.pastedLong);
      await write(tester, '');
      expect(face.typing, isFalse);
    });

    testWidgets('takes the message when the service accepts it, thanks when it thanks, and not one it refused', (
      tester,
    ) async {
      final client = bento();
      await openTalk(tester, client);
      final face = Watcher(tester, _bento);
      List<FoldieReaction> taken() => [
        for (final each in face.played)
          if (each == FoldieReaction.received || each == FoldieReaction.thanked) each,
      ];
      await writeAndSend(tester, 'Valeu!');
      expect(taken(), isEmpty);
      client.accept(client.idOf<PostMessage>());
      await tester.pumpAndSettle();
      expect(taken(), [FoldieReaction.thanked]);
      await writeAndSend(tester, 'oi');
      client.reject(client.idOf<PostMessage>(), CommandRejectionKnown.notFound);
      await tester.pumpAndSettle();
      expect(taken(), hasLength(1));
      await writeAndSend(tester, 'Pode seguir');
      client.accept(client.idOf<PostMessage>());
      await tester.pumpAndSettle();
      expect(taken(), [FoldieReaction.thanked, FoldieReaction.received]);
    });

    testWidgets("drops the owner's typing after three seconds, when the field loses focus, and when it closes", (
      tester,
    ) async {
      await openTalk(tester, bento());
      final face = Watcher(tester, _bento);
      await tester.enterText(composerField, 'r');
      await tester.pump(typingQuiet - const Duration(milliseconds: 1));
      await tester.enterText(composerField, 'ra');
      await tester.pump(typingQuiet - const Duration(milliseconds: 1));
      expect(face.typing, isTrue);
      await tester.pump(const Duration(milliseconds: 1));
      expect(face.typing, isFalse);
      await write(tester, 'ras');
      expect(face.typing, isTrue);
      FocusManager.instance.primaryFocus!.unfocus();
      await tester.pumpAndSettle();
      expect(face.typing, isFalse);
      expect(inField(tester), 'ras');
      await write(tester, 'rasc');
      expect(face.typing, isTrue);
      await goTo(tester, null);
      expect(face.typing, isFalse);
    });
  });
}

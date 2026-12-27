import 'package:app/routes/route.dart';
import 'package:app/screens/talk/message_row.dart';
import 'package:app/words/time.dart';
import 'package:flutter_test/flutter_test.dart';

import '../talk/talk_kit.dart';
import 'routines_kit.dart' show dayAt, planned, weekly, workdays;

/// What a routine wrote, in the conversation where it runs.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = noon.toLocal);
  tearDown(() => deviceNow = DateTime.now);

  const id = RoutineId('r1');
  Message asked({String name = 'Resumo da manhã', RunObstacle? late, bool marked = true}) => Message(
    messageId: const MessageId('m1'),
    channelId: const ChannelId('c1'),
    author: const RoutineAuthor(routineId: id),
    text: 'Resuma o que mudou.',
    sentAt: dayAt(0, 10),
    state: MessageStateKnown.complete,
    attachments: const [],
    routine: marked ? RoutineMark(name: name, dueAt: dayAt(0, 8), lateWhy: late) : null,
  );

  Future<void> show(WidgetTester tester, Message message, {bool isThere = true, double textScale = 1}) async {
    final client = bento(messages: [message]);
    client.change(
      (state) => state.copyWith(
        routines: readRoutines([if (isThere) planned('r1', 'Bento', 'Outro nome agora', 'x', weekly(workdays, 8))]),
      ),
    );
    await openTalk(tester, client, textScale: textScale);
  }

  List<String> said(WidgetTester tester) => [for (final text in texts(tester, find.byType(MessageView))) plain(text)];

  testWidgets('says the name that the routine had then, and leads to it', (tester) async {
    await show(tester, asked());
    expect(said(tester), containsAll(['Resumo da manhã', 'Resuma o que mudou.', '10:00']));
    expect(said(tester), isNot(contains('Autor desconhecido')));
    expect(ownBalloons(tester), isEmpty, reason: 'the owner did not write it now');
    await tester.tap(find.bySemanticsLabel(RegExp('Abrir a rotina .*Resumo da manhã')));
    await tester.pumpAndSettle();
    expect(tester.router.value, const RoutineRoute(id));
    await tester.tap(find.bySemanticsLabel('Voltar à conversa'));
    await tester.pumpAndSettle();
    expect(tester.router.value, const TalkRoute(ChannelId('c1')));
  });

  testWidgets('says when it was due, and why it was late', (tester) async {
    await show(tester, asked(late: RunObstacleKnown.computerOff));
    expect(said(tester), contains('10:00 · Era para as 8h. O computador estava desligado.'));
    await show(tester, asked(late: const RunObstacleUnknown('storm')));
    expect(said(tester).join(), isNot(contains('storm')));
  });

  testWidgets('of one that is gone keeps its name, and leads nowhere', (tester) async {
    await show(tester, asked(), isThere: false);
    expect(said(tester), contains('Resumo da manhã'));
    expect(find.bySemanticsLabel(RegExp('Abrir a rotina')), findsNothing);
  });

  testWidgets('without its mark still says that a routine wrote it', (tester) async {
    await show(tester, asked(marked: false), isThere: false);
    expect(said(tester), contains('Rotina sem nome'));
  });

  testWidgets('cuts nothing with letters twice as large', (tester) async {
    await show(
      tester,
      asked(name: 'Um nome de quarenta letras para a rotina', late: RunObstacleKnown.botBusy),
      textScale: 2,
    );
    expect(tester.takeException(), isNull);
  });
}

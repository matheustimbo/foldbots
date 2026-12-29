import 'package:app/screens/talk/at_work.dart';
import 'package:app/words/time.dart';
import 'package:flutter_test/flutter_test.dart';

import 'talk_kit.dart';

/// The line under the last message while the bot is at work and no answer of it is coming in yet.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = DateTime.parse(sampleTime(125).value).toLocal);
  tearDown(() => deviceNow = DateTime.now);

  final asked = aMessage('a', channel: 'c1', text: 'Separa as fotos.', sentAt: sampleTime(0));
  Message answer(String id, {MessageStateKnown state = MessageStateKnown.complete, int at = 110}) =>
      aMessage(id, channel: 'c1', bot: 'bento', text: 'Um momento.', state: state, sentAt: sampleTime(at));

  /// What the line says, or null when there is none.
  Future<String?> says(
    WidgetTester tester, {
    BotActivity activity = BotActivityKnown.working,
    List<Message>? messages,
    FakeClient Function(FakeClient client)? with_,
  }) async {
    final client = bento(activity: activity, messages: messages ?? [asked]);
    await openTalk(tester, with_?.call(client) ?? client);
    final line = find.byType(AtWork);
    return line.evaluate().isEmpty ? null : texts(tester, line).join(' ');
  }

  testWidgets('it says what the bot does, and since how long the owner waits', (tester) async {
    expect(await says(tester, activity: BotActivityKnown.thinking), 'Pensando · há 2 min');
  });

  testWidgets('it says so of a bot that works', (tester) async {
    expect(await says(tester), 'Trabalhando · há 2 min');
  });

  testWidgets('an activity that this build cannot name is work', (tester) async {
    expect(await says(tester, activity: const BotActivityUnknown('dreaming')), 'Em atividade · há 2 min');
  });

  testWidgets('it says no time with no message to count from', (tester) async {
    expect(await says(tester, messages: [answer('b', at: 0)]), 'Trabalhando');
  });

  testWidgets('it counts from what the owner said, not from what the bot said since', (tester) async {
    expect(await says(tester, messages: [asked, answer('b')]), 'Trabalhando · há 2 min');
  });

  testWidgets('it is not there while an answer comes in, in its own balloon', (tester) async {
    expect(
      await says(
        tester,
        messages: [
          asked,
          answer('b', state: MessageStateKnown.writing),
        ],
      ),
      isNull,
    );
  });

  for (final activity in [
    BotActivityKnown.idle,
    BotActivityKnown.awaitingApproval,
    BotActivityKnown.asking,
    BotActivityKnown.done,
    BotActivityKnown.paused,
    BotActivityKnown.error,
    BotActivityKnown.rateLimited,
  ]) {
    testWidgets('it is not there for a bot that is ${activity.name}', (tester) async {
      expect(await says(tester, activity: activity), isNull);
    });
  }

  testWidgets('it comes and goes as the bot starts and stops', (tester) async {
    final client = bento(messages: [asked]);
    await openTalk(tester, client);
    expect(find.byType(AtWork), findsNothing);
    void does(BotActivity activity) => client.change(
      (state) => state.copyWith(
        bots: [aBot('bento', name: 'Bento', activity: activity)],
      ),
    );
    does(BotActivityKnown.working);
    await tester.pumpAndSettle();
    expect(find.byType(AtWork), findsOneWidget);
    does(BotActivityKnown.idle);
    await tester.pumpAndSettle();
    expect(find.byType(AtWork), findsNothing);
  });

  testWidgets('it is not there when what is known of the bot may be old', (tester) async {
    expect(
      await says(tester, with_: (client) => client..change((state) => state.copyWith(computerAway: true))),
      isNull,
    );
  });
}

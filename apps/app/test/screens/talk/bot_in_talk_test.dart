import 'package:app/routes/route.dart';
import 'package:app/routes/router.dart';
import 'package:app/screens/channel/channel_arrived.dart';
import 'package:app/screens/edit_bot/bot_stands.dart';
import 'package:app/screens/new_bot/first_bot.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/talk_header.dart';
import 'package:app/screens/talk/talk_watch.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldies_flutter/foldies_flutter.dart';

import 'talk_kit.dart';

/// What the state of a bot puts in its conversation: the cards have tests of their own, and here they are in their place.
void main() {
  setUpAll(loadFonts);

  const space = [Space(spaceId: SpaceId('space-1'), name: 'Oficina')];
  FakeClient withBento(Bot bot, {List<Message> messages = const []}) => FakeClient(
    aState(
      bots: [bot],
      channels: [
        aChannel('c1', bots: ['bento'], last: messages.lastOrNull),
      ],
      messages: messages,
    ).copyWith(spaces: space),
  );
  final hello = aMessage('m1', channel: 'c1', bot: 'bento', text: 'Oi. O que vamos fazer?');
  AppRoute route(WidgetTester tester) => RouterScope.of(tester.element(find.byType(TalkWatch))).value;

  testWidgets('a first bot with nothing said offers what to ask, and the text goes whole to the field', (tester) async {
    final client = withBento(aBot('bento', name: 'Bento'));
    await openTalk(tester, client, size: const Size(1000, 1200));
    expect(find.byType(Arrived), findsOneWidget);
    expect(find.text(t.conversation.empty), findsNothing);
    final request = t.newBot.arrived.requests.first;
    await press(tester, request);
    expect(postedIn(client), isEmpty, reason: 'the owner sends it');
    expect(isInField(tester), isTrue);
    expect([inField(tester), selectedInField(tester)], [request, TextSelection.collapsed(offset: request.length)]);
    await types(tester, '!');
    expect(inField(tester), '$request!');
  }, variant: TargetPlatformVariant.desktop());

  testWidgets('an arrival stands in the middle of the conversation, and so when its messages were read late', (
    tester,
  ) async {
    final client = withBento(aBot('bento', name: 'Bento'));
    final read = client.state.histories;
    client.change((state) => state.copyWith(histories: const {}));
    await openTalk(tester, client);
    expect(find.byType(Arrived), findsNothing);
    client.change((state) => state.copyWith(histories: read));
    await tester.pumpAndSettle();
    // What is not under the header nor under the field.
    final head = tester.getRect(find.byType(TalkHeader)).bottom;
    final middle = (head + tester.getRect(find.byType(Composer)).top) / 2;
    // From the top of the face to the foot of the last thing to ask, which have 20 px over and under them.
    final last = find.ancestor(of: find.text(t.newBot.arrived.requests.last), matching: find.byType(Press));
    final top = tester.getRect(find.descendant(of: find.byType(Arrived), matching: find.byType(Foldie))).top;
    expect((top + tester.getRect(last).bottom) / 2, moreOrLessEquals(middle, epsilon: 8));
  });

  testWidgets('with something said there is no arrival', (tester) async {
    await openTalk(tester, withBento(aBot('bento', name: 'Bento'), messages: [hello]));
    expect(find.byType(Arrived), findsNothing);
  });

  testWidgets('a channel with nothing said has its own arrival', (tester) async {
    final client = bento(
      others: [aBot('jade')],
      channels: [
        aChannel('team', name: 'Equipe', bots: ['bento', 'jade']),
      ],
    )..change((state) => state.copyWith(spaces: space));
    await openTalk(tester, client, at: '#/c/team');
    expect(find.byType(ChannelArrived), findsOneWidget);
    expect(find.byType(Arrived), findsNothing);
  });

  testWidgets('a paused bot says so over the field, and goes on from there', (tester) async {
    final client = withBento(aBot('bento', name: 'Bento', paused: true), messages: [hello]);
    await openTalk(tester, client);
    final held = find.byType(Held);
    expect(tester.getBottomLeft(held).dy, lessThanOrEqualTo(tester.getTopLeft(find.byType(Composer)).dy));
    await press(tester, t.editBot.resume.name);
    expect(client.commandsOf<ResumeBot>().single.botId, const BotId('bento'));
  });

  testWidgets('a bot with no folder says which one it was', (tester) async {
    final client = withBento(
      aBot('bento', name: 'Bento', activity: BotActivityKnown.error, trouble: BotTroubleKnown.folderGone),
      messages: [hello],
    );
    await openTalk(tester, client);
    expect(client.commandsOf<ReadBotSettings>().single.botId, const BotId('bento'));
    const settings = BotSettings(
      folder: FolderPath('Projetos/convites'),
      acts: ActsKnown.directly,
      publishes: PublishesKnown.asksToSend,
      strength: StrengthKnown.strongest,
    );
    client.reply(client.idOf<ReadBotSettings>(), const BotSettingsRead(botId: BotId('bento'), settings: settings));
    await tester.pumpAndSettle();
    expect(saysOnScreen(tester, 'convites'), isTrue);
  });

  testWidgets('a bot with no folder says so, and leads to where the owner chooses one', (tester) async {
    final client = withBento(
      aBot('bento', name: 'Bento', activity: BotActivityKnown.error, trouble: BotTroubleKnown.folderGone),
      messages: [hello],
    );
    await openTalk(tester, client);
    expect(find.byType(NoFolder), findsOneWidget);
    await press(tester, t.noFolder.choose);
    expect(route(tester), isA<EditBotRoute>());
  });

  testWidgets('a bot that was asked and gives no sign says so at the end, after two minutes', (tester) async {
    final now = Timestamp(
      DateTime.fromMillisecondsSinceEpoch(FakeClient().serviceNow(), isUtc: true).toIso8601String(),
    );
    final client = withBento(
      aBot('bento', name: 'Bento'),
      messages: [
        hello,
        aMessage('m2', channel: 'c1', text: 'Confere a planilha?', sentAt: now),
      ],
    );
    await openTalk(tester, client);
    expect(find.byType(Silent), findsNothing);
    await tester.pump(const Duration(milliseconds: silentMs));
    await tester.pumpAndSettle();
    expect(find.byType(Silent), findsOneWidget);
  });
}

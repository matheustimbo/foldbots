import 'package:app/store/channels.dart';
import 'package:app/store/groups.dart';
import 'package:app/store/select.dart';
import 'package:app/store/stand_in.dart';
import 'package:app/words/words.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import '../kit.dart';

void main() {
  late StandInClient client;
  late Map<String, int> builds;
  int count(String what) => builds[what] = (builds[what] ?? 0) + 1;

  setUp(() {
    client = StandInClient(space([bot('Bento'), bot('Pipa')]));
    builds = {};
  });

  Widget talkOf(String name) => Select(
    (state) => talkIn(state, talkWith(name)),
    builder: (context, talk, _) {
      count(name);
      return Text('${talk?.lastMessage?.text}', textDirection: TextDirection.ltr);
    },
  );

  Future<void> show(WidgetTester tester, Widget child) => tester.pumpWidget(ClientScope(client: client, child: child));

  testWidgets('an event of one conversation rebuilds nothing of another', (tester) async {
    await show(tester, Column(children: [talkOf('Bento'), talkOf('Pipa')]));
    expect(builds, {'Bento': 1, 'Pipa': 1});
    client.change((state) => hears(state, talkWith('Bento'), said('oi')));
    await tester.pump();
    expect(find.text('oi'), findsOneWidget);
    expect(builds, {'Bento': 2, 'Pipa': 1});
  });

  testWidgets('an event that changes none of it rebuilds nothing', (tester) async {
    await show(tester, talkOf('Bento'));
    client.change((state) => state.copyWith(status: ConnectionStatus.offline));
    await tester.pump();
    expect(builds, {'Bento': 1});
  });

  testWidgets('a list of rows made anew is the same when its rows are', (tester) async {
    await show(
      tester,
      Select(
        (state) => groupsOf(state).talks.length,
        builder: (context, n, _) {
          count('talks');
          return const SizedBox();
        },
      ),
    );
    client.change((state) => hears(state, talkWith('Bento'), said('oi')));
    await tester.pump();
    expect(builds, {'talks': 1});
  });

  testWidgets('goes to the new conversation when its pick does', (tester) async {
    client.change((state) => hears(state, talkWith('Pipa'), said('sou a Pipa')));
    await show(tester, talkOf('Bento'));
    await show(tester, talkOf('Pipa'));
    expect(find.text('sou a Pipa'), findsOneWidget);
  });

  testWidgets('shows no name as the service sent it', (tester) async {
    client = StandInClient(space([bot('\u202EBento', job: '\u200B'), bot('\u200B')]));
    late ClientState state;
    await show(tester, Select((now) => state = now, builder: (context, _, _) => const SizedBox()));
    expect([for (final bot in state.bots) (bot.name, bot.job)], [('Bento', null), (t.bot.unnamed, null)]);
  });

  testWidgets('a bot that cannot work until the owner acts shows as stopped', (tester) async {
    client = StandInClient(space([bot('Bento', trouble: BotTroubleKnown.folderGone)]));
    late ClientState state;
    await show(tester, Select((now) => state = now, builder: (context, _, _) => const SizedBox()));
    expect(state.bots.single.activity, BotActivityKnown.error);
  });
}

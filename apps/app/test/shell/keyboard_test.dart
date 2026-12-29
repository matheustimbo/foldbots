import 'package:app/routes/route.dart';
import 'package:app/screens/home/home_list.dart';
import 'package:app/screens/home/search_field.dart';
import 'package:app/screens/talk/talk_screen.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// A phone's keyboard comes over the foot of the app.
void main() {
  setUpAll(loadFonts);
  final client = FakeClient(space([bot('Bento')]));
  Future<void> type(WidgetTester tester, double tall) async {
    tester.view.viewInsets = FakeViewPadding(bottom: tall);
    await tester.pumpAndSettle();
  }

  testWidgets('a page ends over it', (tester) async {
    await showApp(tester, client: client, at: const TalkRoute(ChannelId('talk-Bento')).hash);
    double end() => tester.getRect(find.byType(TalkScreen)).bottom;
    expect(end(), 844);
    await type(tester, 300);
    expect(end(), 544);
    expect(MediaQuery.viewInsetsOf(tester.element(find.byType(TalkScreen))).bottom, 0);
    await type(tester, 0);
    expect(end(), 844);
  });

  testWidgets('the list ends over it, with the search right there', (tester) async {
    await showApp(tester, client: client);
    await type(tester, 300);
    expect(tester.getRect(find.byType(HomeList)).bottom, 544);
    expect(tester.getRect(find.byType(SearchField)).bottom, 544 - 13);
  });

  // Safari on an iPad on its side, with its tabs: 688 for the page, and the keyboard takes 422 of them. A field that is made
  // anew as the keyboard comes closes it at once, and the owner sees none.
  group('on an iPad on its side, the field of a page keeps the keyboard that it opened:', () {
    final state = space(
      [bot('Bento'), bot('Pipa')],
      channels: [
        channel('casa', 'casa', ['Bento', 'Pipa']),
      ],
    );
    for (final (name, at) in <(String, AppRoute)>[
      ('a new bot', FixedRoute.newBot),
      ('a new folder', FixedRoute.botFolder),
      ('a new channel', FixedRoute.newChannel),
      ('a message', const TalkRoute(ChannelId('talk-Bento'))),
      ('a bot that is there', const EditBotRoute(EditPart.all, BotId('bot-Bento'))),
      ('a channel that is there', const EditChannelRoute(ChannelId('casa'))),
      ('a routine', const NewRoutineRoute()),
    ]) {
      testWidgets(name, (tester) async {
        await showApp(tester, client: FakeClient(state), size: const Size(1180, 688), at: at.hash);
        // The list beside the page has the search.
        final fields = find.byWidgetPredicate((it) => it is EditableText && it.focusNode.debugLabel != 'the search');
        final count = fields.evaluate().length;
        expect(count, greaterThan(0));
        for (var i = 0; i < count; i++) {
          await tester.ensureVisible(fields.at(i));
          await tester.pumpAndSettle();
          final field = tester.state<EditableTextState>(fields.at(i));
          field.widget.focusNode.requestFocus();
          await tester.pump();
          expect(tester.testTextInput.isVisible, isTrue);
          tester.testTextInput.log.clear();
          await type(tester, 422);
          expect(field.mounted, isTrue, reason: 'field $i was made anew');
          expect(field.widget.focusNode.hasPrimaryFocus, isTrue);
          expect(tester.testTextInput.log.map((call) => call.method), isNot(contains('TextInput.clearClient')));
          expect(tester.testTextInput.isVisible, isTrue);
          expect(tester.getRect(fields.at(i)).bottom, lessThanOrEqualTo(688 - 422), reason: 'field $i is under it');
          await type(tester, 0);
          expect(field.mounted, isTrue);
        }
      });
    }
  });
}

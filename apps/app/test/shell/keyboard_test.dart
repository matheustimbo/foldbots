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
}

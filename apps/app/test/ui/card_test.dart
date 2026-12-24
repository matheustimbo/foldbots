import 'package:app/ui/card.dart';
import 'package:app/ui/icon.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../app_kit.dart';

void main() {
  setUpAll(loadFonts);

  testWidgets('what is at the end of the head of a letter goes under its title when both do not fit', (tester) async {
    const card = PaperCard(
      icon: Pic.link,
      head: 'Link para um aparelho',
      aside: Text('Vale por 5:00'),
      says: 'Abra este link no outro aparelho.',
    );
    Rect of(String text) => tester.getRect(find.text(text));
    await showWidget(tester, const Padding(padding: EdgeInsets.all(12), child: card));
    final (title, aside) = (of('Link para um aparelho'), of('Vale por 5:00'));
    expect((aside.center.dy - title.center.dy).abs(), lessThan(2));
    expect(aside.right, greaterThan(300), reason: 'at the end of the head');
    await showWidget(tester, const Padding(padding: EdgeInsets.all(12), child: card), textScale: 2);
    expect(of('Vale por 5:00').top, greaterThanOrEqualTo(of('Link para um aparelho').bottom));
    await showWidget(
      tester,
      const Padding(padding: EdgeInsets.all(12), child: card),
      size: const Size(320, 700),
      textScale: 2,
    );
    expect(of('Vale por 5:00').top, greaterThanOrEqualTo(of('Link para um aparelho').bottom));
    expect(of('Link para um aparelho').width, greaterThan(180), reason: 'the title has the whole line');
    expect(tester.takeException(), isNull);
  });
}

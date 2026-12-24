import 'package:app/ui/card.dart';
import 'package:app/ui/time_left.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

void main() {
  testWidgets('a countdown builds once a second, stops at nothing left, and gives null with nothing to wait for', (
    tester,
  ) async {
    final client = FakeClient();
    final built = <int?>[];
    Widget count(int? until) => CountDown(
      until: until,
      builder: (context, left) {
        built.add(left?.seconds);
        return TimeRing(left?.part ?? 0);
      },
    );
    await showWidget(tester, count(null), client: client);
    expect(built, [null]);
    built.clear();
    await showWidget(tester, count(client.clock() + 150000), client: client);
    expect(built.last, 150);
    expect(tester.widget<TimeRing>(find.byType(TimeRing)).part, 0.5);
    await showWidget(tester, count(client.clock() - 1), client: client);
    expect(built.last, 0);
    built.clear();
    await tester.pump(const Duration(seconds: 2));
    expect(built, isEmpty);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('the dots move without a build, and the small ones are smaller', (tester) async {
    await showWidget(tester, const Column(mainAxisSize: MainAxisSize.min, children: [Dots(), Dots.small()]));
    expect(tester.getSize(find.byType(Dots).first), const Size(31, 22));
    expect(tester.getSize(find.byType(Dots).last), const Size(25, 18));
    expect(tester.hasRunningAnimations, isTrue);
    final rebuilt = await rebuiltBy(tester, () {});
    expect(rebuilt, isEmpty);
    await tester.pumpWidget(const SizedBox());
  });
}

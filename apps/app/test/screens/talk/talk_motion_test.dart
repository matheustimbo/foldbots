import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/letter.dart';
import 'package:app/screens/talk/message_row.dart';
import 'package:app/screens/talk/talk_motion.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import 'talk_kit.dart';

// What moves in a conversation, once what the owner did is done: nothing here waits for a motion, and nothing of one is
// left on the page.

void main() {
  setUpAll(loadFonts);

  Future<void> after(WidgetTester tester, int ms) async {
    for (var i = 0; i < ms; i += 16) {
      await tester.pump(const Duration(milliseconds: 16));
    }
  }

  TalkMotion motion(WidgetTester tester) => TalkMotion.maybeOf(tester.element(find.byType(Composer)))!;

  /// Where [finder] is seen, which is not where it stands while it moves.
  Rect seen(WidgetTester tester, Finder finder) {
    final box = tester.renderObject<RenderBox>(finder);
    return MatrixUtils.transformRect(motion(tester).drawnAt(box), Offset.zero & box.size);
  }

  Future<void> open(WidgetTester tester, FakeClient client, {Size size = phone}) async {
    await showApp(tester, client: client, size: size, at: '#/c/c1', moves: true);
    await tester.pump(const Duration(seconds: 2));
    client.tick(1100);
    await after(tester, 100);
    expect(motion(tester).isOn, isFalse, reason: 'the page is there');
  }

  final field = find.descendant(of: find.byType(Composer), matching: find.byType(EditableText));
  Future<void> sends(WidgetTester tester, String text) async {
    await tester.enterText(field, text);
    await after(tester, 300);
    await tester.tap(find.bySemanticsLabel(t.conversation.send));
    await tester.pump();
  }

  testWidgets('a message leaves the field at once, and is seen to rise from it', (tester) async {
    final client = bento();
    await open(tester, client);
    await sends(tester, 'Oi, Bento');
    expect(postedIn(client), ['Oi, Bento']);
    expect(tester.widget<EditableText>(field).controller.text, isEmpty);
    final words = find.descendant(of: find.byType(OwnBalloon), matching: find.textContaining('Oi, Bento'));
    await after(tester, 48);
    expect(seen(tester, words).top, greaterThan(tester.getRect(words).top + 4));
    await after(tester, 400);
    expect(motion(tester).isOn, isFalse);
    expect(seen(tester, words), tester.getRect(words));
  });

  testWidgets('a second message in the middle of the first goes too, and once', (tester) async {
    final client = bento();
    await open(tester, client);
    await sends(tester, 'um');
    await tester.enterText(field, 'dois');
    await tester.pump(const Duration(milliseconds: 30));
    await tester.tap(find.bySemanticsLabel(t.conversation.send));
    await tester.pump(const Duration(milliseconds: 30));
    await after(tester, 700);
    expect(client.commandsOf<PostMessage>().map((post) => post.text), ['um', 'dois']);
    expect(find.byType(OwnBalloon), findsNWidgets(2));
    expect(motion(tester).isOn, isFalse);
  });

  testWidgets('a request folds into the answer that was sent, which goes to the service first', (tester) async {
    final client = bento(requests: [push()]);
    await open(tester, client, size: const Size(390, 1400));
    await after(tester, 1200);
    await tester.tap(find.text('Aprovar'));
    await tester.pump();
    expect(answeredIn(client), ['ask'], reason: 'before anything moves');
    await after(tester, 100);
    expect(motion(tester).receipt, isNotNull);
    // What folds is only a picture: a press goes through it, and answers nothing twice.
    await tester.tapAt(tester.getCenter(find.byType(Letter)));
    await after(tester, 500);
    expect(motion(tester).receipt, isNull);
    expect(answeredIn(client), ['ask']);
    expect(find.text('Aprovar').hitTestable(), findsWidgets, reason: 'what the owner said');
    expect(tester.takeException(), isNull);
  });

  testWidgets('an answer that does not go brings the request back whole, and stops the fold', (tester) async {
    final client = bento(requests: [push()]);
    await open(tester, client, size: const Size(390, 1400));
    await after(tester, 1200);
    await tester.tap(find.text('Aprovar'));
    await after(tester, 60);
    client.reject(client.idOf<AnswerBotRequest>(), CommandRejectionKnown.invalid);
    await tester.pump();
    await tester.pump();
    expect(motion(tester).receipt, isNull);
  });

  testWidgets('the field grows from its foot, and letters that add no line move nothing', (tester) async {
    await open(tester, bento());
    await tester.enterText(field, 'uma linha');
    await tester.pump();
    await tester.pump();
    expect(motion(tester).isOn, isFalse);
    final box = find.byType(Composer);
    final before = tester.getRect(box);
    await tester.enterText(field, 'uma linha\nduas linhas\ntrês linhas');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 16));
    expect(motion(tester).isOn, isTrue);
    expect(tester.getRect(box).bottom, before.bottom);
    expect(tester.getRect(box).height, greaterThan(before.height));
    await after(tester, 300);
    expect(motion(tester).isOn, isFalse);
  });

  testWidgets('with less motion nothing moves, also when it is asked for on the way', (tester) async {
    final client = bento(requests: [push()]);
    await open(tester, client, size: const Size(390, 1400));
    await after(tester, 1200);
    await tester.tap(find.text('Aprovar'));
    await after(tester, 60);
    tester.platformDispatcher.accessibilityFeaturesTestValue = const FakeAccessibilityFeatures(reduceMotion: true);
    await tester.pump();
    await tester.pump();
    expect((motion(tester).isOn, motion(tester).receipt), (false, null));
    await sends(tester, 'Oi');
    expect(motion(tester).isOn, isFalse);
  });

  testWidgets('leaving in the middle leaves nothing behind', (tester) async {
    final client = bento(requests: [push()]);
    await open(tester, client, size: const Size(390, 1400));
    await after(tester, 1200);
    await tester.tap(find.text('Aprovar'));
    await after(tester, 60);
    await tester.binding.handlePopRoute();
    await after(tester, 900);
    expect(find.byType(Composer), findsNothing);
    expect(tester.takeException(), isNull);
  });
}

import 'dart:async';

import 'package:app/ui/bot_text.dart';
import 'package:app/ui/shown_picture.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../demo/painted.dart';
import '../screens/talk/talk_kit.dart';

// The pictures that a bot shows, in the conversation.

const _words = 'Um gráfico de barras';
const _file = FileId('f1');

/// A client whose bot said [text] and shows [files] in it.
FakeClient _shows(String text, List<MessageFile> files, {MessageState state = MessageStateKnown.complete}) {
  final client = bento(
    messages: [aMessage('m1', channel: 'c1', bot: 'bento', text: text, state: state, fileCount: files.length)],
  );
  client.change((state) => state.copyWith(files: state.files.withFiles(const MessageId('m1'), files)));
  return client;
}

/// Lets the engine decode, which it does outside of the test's own time.
Future<void> _decoded(WidgetTester tester) async {
  for (var i = 0; i < 6; i++) {
    await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
    await tester.pump();
  }
}

bool _isDrawn(WidgetTester tester, Finder within) => tester
    .widgetList<RawImage>(find.descendant(of: within, matching: find.byType(RawImage)))
    .any((it) => it.image != null);

void main() {
  setUpAll(loadFonts);
  final shown = find.byType(ShownPicture);
  final p = t.conversation.picture;

  testWidgets('stands where the bot put it, between its words, and is drawn once its bytes are here', (tester) async {
    final semantics = tester.ensureSemantics();
    const text = 'Veja como ficou:\n$_words\nGostou?';
    final client = _shows(text, [aPicture('f1', of: text, words: _words, width: 800, height: 400)]);
    final waits = Completer<void>();
    client
      ..filesWait = waits.future
      ..fileBytes[_file] = (await tester.runAsync(() => painted(800, 400)))!;
    await openTalk(tester, client);
    expect(client.filesAsked, [_file]);
    // Its room and its words are there first.
    final room = tester.getSize(shown);
    expect(room.width / room.height, closeTo(2, 0.02));
    expect(find.descendant(of: shown, matching: find.text(_words)), findsOneWidget);
    expect(_isDrawn(tester, shown), isFalse);
    expect(find.semantics.byLabel('$_words. ${p.coming}'), findsOne);

    client.filesWait = null;
    waits.complete();
    await tester.pump();
    await _decoded(tester);
    expect(_isDrawn(tester, shown), isTrue);
    expect(tester.getSize(shown), room);
    expect(find.semantics.byLabel(_words), findsOne);
    final words = find.byType(MessageText);
    expect(words, findsNWidgets(2));
    expect(tester.getBottomLeft(words.first).dy, lessThan(tester.getTopLeft(shown).dy));
    expect(tester.getTopLeft(words.last).dy, greaterThan(tester.getBottomLeft(shown).dy));
    semantics.dispose();
  });

  testWidgets('opens large, and closes by its button, Escape and the back of the device', (tester) async {
    final client = _shows(_words, [aPicture('f1', of: _words, words: _words)]);
    client.fileBytes[_file] = (await tester.runAsync(() => painted(640, 480)))!;
    await openTalk(tester, client);
    await _decoded(tester);
    final large = find.byType(InteractiveViewer);
    Future<void> open() async {
      await tester.tap(shown);
      await tester.pump();
      await _decoded(tester);
      expect(large, findsOneWidget);
      expect(tester.getSize(large), tester.view.physicalSize / tester.view.devicePixelRatio);
      expect(_isDrawn(tester, large), isTrue);
    }

    await open();
    await tester.tap(find.bySemanticsLabel(p.close));
    await tester.pump();
    expect(large, findsNothing);
    await open();
    await tester.sendKeyEvent(LogicalKeyboardKey.escape);
    await tester.pump();
    expect(large, findsNothing);
    // The conversation is still there.
    expect(shown, findsOneWidget);
    await open();
    await tester.binding.handlePopRoute();
    await tester.pump();
    expect(large, findsNothing);
    expect(shown, findsOneWidget);
    // It goes with its conversation.
    await open();
    await goTo(tester, null);
    expect(large, findsNothing);
  });

  testWidgets('says in words that it is coming, and why it cannot be had', (tester) async {
    const text = 'Aqui: $_words.';
    final client = _shows(text, [aPicture('f1', of: text, words: _words, state: FileStateKnown.coming)]);
    await openTalk(tester, client);
    expect(find.text(p.coming), findsOneWidget);
    void now(MessageFile file) =>
        client.event(MessageFilesChanged(channelId: talkId, messageId: const MessageId('m1'), files: [file]));
    for (final why in FileMissingKnown.values) {
      now(aPicture('f1', of: text, words: _words, missing: why));
      await tester.pump();
      expect(find.text(p.missing(why)), findsOneWidget, reason: why.name);
      expect(find.descendant(of: shown, matching: find.text(_words)), findsOneWidget);
    }
    now(aPicture('f1', of: text, words: _words, missing: const FileMissingUnknown('tooPretty')));
    await tester.pump();
    expect(find.text(p.missingUnknown), findsOneWidget);
    expect(client.filesAsked, isEmpty);
  });

  testWidgets('that did not come can be asked for again, and one that is gone cannot', (tester) async {
    final client = _shows(_words, [aPicture('f1', of: _words, words: _words)]);
    await openTalk(tester, client);
    expect(find.text(p.notHad), findsOneWidget);
    client.fileBytes[_file] = (await tester.runAsync(() => painted(64, 48)))!;
    await tester.tap(find.text(t.conversation.retry));
    await tester.pump();
    await _decoded(tester);
    expect(_isDrawn(tester, shown), isTrue);
    expect(client.filesAsked, [_file, _file]);

    final gone = _shows(_words, [aPicture('f2', of: _words, words: _words)])..fileTrouble = FileTrouble.gone;
    await openTalk(tester, gone);
    expect(find.text(p.missing(FileMissingKnown.removed)), findsOneWidget);
    expect(find.text(t.conversation.retry), findsNothing);
  });

  testWidgets('whose bytes are no picture says so', (tester) async {
    final client = _shows(_words, [aPicture('f1', of: _words, words: _words)]);
    client.fileBytes[_file] = Uint8List.fromList(List.filled(64, 7));
    await openTalk(tester, client);
    await _decoded(tester);
    expect(find.text(p.broken), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('never takes more room than the window has, nor less than a finger needs', (tester) async {
    for (final (width, height) in [(8000, 5), (5, 8000), (1, 1), (4000, 3000)]) {
      final client = _shows(_words, [aPicture('f1', of: _words, words: _words, width: width, height: height)]);
      client.fileBytes[_file] = (await tester.runAsync(() => painted(20, 20)))!;
      await openTalk(tester, client, size: const Size(320, 568));
      final RenderBox box = tester.renderObject(find.descendant(of: shown, matching: find.byType(ClipRRect)));
      expect(box.size.width, inInclusiveRange(44, 320), reason: '$width x $height');
      expect(box.size.height, inInclusiveRange(44, 400), reason: '$width x $height');
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox());
    }
  });

  testWidgets('decodes no more than it draws', (tester) async {
    final client = _shows(_words, [aPicture('f1', of: _words, words: _words, width: 3000, height: 2000)]);
    client.fileBytes[_file] = (await tester.runAsync(() => painted(3000, 2000)))!;
    await openTalk(tester, client);
    await _decoded(tester);
    final image = tester.widget<RawImage>(find.descendant(of: shown, matching: find.byType(RawImage))).image!;
    final ratio = tester.view.devicePixelRatio;
    expect(image.width, lessThanOrEqualTo((420 * ratio).ceil()));
  });
}

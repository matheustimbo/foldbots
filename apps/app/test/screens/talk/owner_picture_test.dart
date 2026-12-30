import 'package:app/screens/talk/composer.dart';
import 'package:app/screens/talk/message_row.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/said.dart';
import 'package:app/ui/shown_picture.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';

import '../../demo/painted.dart';
import 'talk_kit.dart';

/// The device gives so many pictures when it is asked for some.
Future<void> gives(WidgetTester tester, int count) async {
  final bytes = (await tester.runAsync(() => painted(80, 40)))!;
  const channel = MethodChannel('foldbots/pictures');
  final messenger = TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
  messenger.setMockMethodCallHandler(channel, (call) async => List.filled(count, bytes));
  addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
}

Finder button(String label) => find.byWidgetPredicate((w) => w is Press && w.label == label);

Future<void> tap(WidgetTester tester, String label) async {
  await tester.tap(button(label));
  await tester.pumpAndSettle();
}

void main() {
  setUpAll(loadFonts);
  testWidgets('the owner can remove a preview and retry an upload without a caption', (tester) async {
    final client = bento();
    await gives(tester, 2);

    await openTalk(tester, client);
    await tap(tester, 'Adicionar imagem');
    await tap(tester, 'Remover imagem 1');
    client.uploadFails = true;
    await tap(tester, t.conversation.send);
    expect(client.commandsOf<PostMessage>(), isEmpty);
    expect(find.textContaining('Tente enviar de novo'), findsOneWidget);
    client.uploadFails = false;
    await tap(tester, t.conversation.send);
    expect(client.commandsOf<PostMessage>().single.attachments, hasLength(1));
    expect(find.byType(Composer), findsOneWidget);
  });

  for (final has in [true, false]) {
    testWidgets('on a Mac a paste is ${has ? 'the pictures alone' : 'the text, when there is no picture'}', (
      tester,
    ) async {
      final bytes = (await tester.runAsync(() => painted(80, 40)))!;
      const channel = MethodChannel('foldbots/pictures');
      final messenger = tester.binding.defaultBinaryMessenger;
      final asked = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        asked.add(call.method);
        return call.method == 'hasPictures' ? has : [bytes];
      });
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.getData') return {'text': 'casa-da-ana.png'};
        if (call.method == 'Clipboard.hasStrings') return {'value': true};
        return null;
      });
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        messenger.setMockMethodCallHandler(SystemChannels.platform, null);
      });
      await openTalk(tester, bento());
      await tester.tap(find.descendant(of: find.byType(Composer), matching: find.byType(EditableText)));
      await tester.pump();
      await tester.sendKeyDownEvent(LogicalKeyboardKey.metaLeft);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.keyV);
      await tester.pumpAndSettle();
      await tester.sendKeyRepeatEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.keyV);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.metaLeft);
      await tester.pumpAndSettle();
      final field = tester.widget<EditableText>(
        find.descendant(of: find.byType(Composer), matching: find.byType(EditableText)),
      );
      expect(field.controller.text, has ? '' : 'casa-da-ana.png');
      expect(button('Remover imagem 1'), has ? findsOneWidget : findsNothing);
      expect(asked, has ? ['hasPictures', 'paste'] : ['hasPictures']);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  }

  testWidgets('the owner sees a sent picture in history', (tester) async {
    final client = bento(
      messages: [aMessage('mine', channel: 'c1', text: '📷', fileCount: 1)],
    );
    client.change(
      (s) => s.copyWith(
        files: s.files.withFiles(const MessageId('mine'), [aPicture('mine', of: '📷', words: '📷')]),
      ),
    );
    await openTalk(tester, client);
    expect(find.byType(ShownPicture), findsOneWidget);
  });

  testWidgets('a picture not sent yet stays in its conversation', (tester) async {
    final client = bento(
      others: [aBot('vega', name: 'Vega')],
      channels: [
        aChannel('team', name: 'Equipe', bots: ['bento', 'vega']),
      ],
    );
    await gives(tester, 1);
    await openTalk(tester, client);
    await tap(tester, 'Adicionar imagem');
    expect(button('Remover imagem 1'), findsOneWidget);
    await goTo(tester, 'team');
    expect(button('Remover imagem 1'), findsNothing);
    await write(tester, 'Oi');
    await tap(tester, t.conversation.send);
    expect(client.commandsOf<PostMessage>().single.attachments, isEmpty);
    await goTo(tester, 'c1');
    expect(button('Remover imagem 1'), findsOneWidget);
  });

  testWidgets('a service that takes no pictures is asked for none', (tester) async {
    final client = bento();
    client.change((s) => s.copyWith(abilities: {...s.abilities}..remove(AbilityKnown.attachments)));
    await openTalk(tester, client);
    expect(button('Adicionar imagem'), findsNothing);
  });

  testWidgets('the owner sees the pictures of a message on its way', (tester) async {
    final client = bento();
    await gives(tester, 2);
    await openTalk(tester, client);
    await tap(tester, 'Adicionar imagem');
    await tap(tester, t.conversation.send);
    expect(find.byType(SentPicture), findsNWidgets(2));
    expect(find.descendant(of: find.byType(OutgoingMessage), matching: find.byType(Said)), findsNothing);
  });

  testWidgets('the characters that stand for the pictures are not in the words of the owner', (tester) async {
    Message sent(String text, int count) => aMessage('m', channel: 'c1', text: text, fileCount: count);
    expect(captionOf(sent('📷📷📷', 3)), '');
    expect(captionOf(sent('Olha 📷\n📷📷', 2)), 'Olha 📷');
    expect(captionOf(sent('Olha\n\n📷', 1)), 'Olha\n');
  });

  // Flutter's own cache counts the pixels alone, and keeps the bytes that they came from.
  testWidgets('a picture of the owner leaves nothing in the cache of the pictures of all the app', (tester) async {
    final cache = PaintingBinding.instance.imageCache..clear();
    int kept() => cache.currentSize + cache.liveImageCount + cache.pendingImageCount;
    Future<void> isDrawn(Finder within) async {
      final drawn = find.descendant(
        of: within,
        matching: find.byWidgetPredicate((w) => w is RawImage && w.image != null),
      );
      for (var i = 0; i < 20 && drawn.evaluate().isEmpty; i++) {
        await tester.runAsync(() => Future<void>.delayed(const Duration(milliseconds: 20)));
        await tester.pump();
      }
      expect(drawn, findsOneWidget);
    }

    await gives(tester, 1);
    await openTalk(tester, bento());
    await tap(tester, 'Adicionar imagem');
    await isDrawn(button('Remover imagem 1'));
    expect(kept(), 0);
    await tap(tester, t.conversation.send);
    await isDrawn(find.byType(SentPicture));
    expect(kept(), 0);
  });

  testWidgets('no more pictures wait to be sent than the service keeps, of all the conversations', (tester) async {
    final client = bento(
      channels: [
        for (var i = 0; i < 4; i++) aChannel('more$i', name: 'Canal $i', bots: ['bento']),
      ],
    );
    await gives(tester, 8);
    await openTalk(tester, client);
    await tap(tester, 'Adicionar imagem');
    for (var i = 0; i < 3; i++) {
      await goTo(tester, 'more$i');
      await tap(tester, 'Adicionar imagem');
      expect(button('Remover imagem 1'), findsOneWidget);
    }
    await goTo(tester, 'more3');
    await tap(tester, 'Adicionar imagem');
    expect(button('Remover imagem 1'), findsNothing);
    expect(find.text(t.conversation.picture.waiting), findsOneWidget);
    // Those of a conversation that is gone wait no more.
    client.change((s) => s.copyWith(channels: s.channels.where((c) => c.channelId.value != 'more0').toList()));
    await tester.pumpAndSettle();
    await tap(tester, 'Adicionar imagem');
    expect(button('Remover imagem 1'), findsOneWidget);
  });
}

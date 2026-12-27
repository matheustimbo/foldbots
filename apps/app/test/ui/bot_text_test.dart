import 'package:app/ui/bot_text.dart';
import 'package:app/ui/patch.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/scroll_box.dart';
import 'package:app/ui/selectable.dart';
import 'package:app/words/words.dart' show t;
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart' hide Link;

import '../app_kit.dart';
import '../demo/every_mark.dart';

// What a bot writes, as the owner sees it. The bot is a confined program: each rule here is tested as an attack.

Message message(String text, {bool writing = false, Author? author}) => Message(
  messageId: const MessageId('m-1'),
  channelId: talkWith('Nina'),
  author: author ?? BotAuthor(botId: botNamed('Nina')),
  sentAt: minutesBefore(1),
  text: text,
  attachments: const [],
  state: writing ? MessageStateKnown.writing : MessageStateKnown.complete,
);

const time = Text('10:00', key: Key('time'));

Future<TestDevice> show(
  WidgetTester tester,
  String text, {
  bool writing = false,
  Size size = phone,
  double scale = 1,
}) => showWidget(
  tester,
  SingleChildScrollView(
    child: SelectableWords(
      child: MessageText(message(text, writing: writing), after: time),
    ),
  ),
  size: size,
  textScale: scale,
);

/// The text of each paragraph on screen, but for the app's time.
List<String> said(WidgetTester tester) => [
  for (final element in find.byType(RichText).evaluate())
    if (element.findAncestorWidgetOfExactType<Text>()?.key != const Key('time'))
      (element.widget as RichText).text.toPlainText(includePlaceholders: false).replaceAll('\u2002', ''),
];

/// The words of each link, as a screen reader says them, joined for the ones in many styles.
Iterable<TextSpan> _spansOf(WidgetTester tester) sync* {
  final spans = <TextSpan>[];
  for (final text in tester.widgetList<RichText>(find.byType(RichText))) {
    text.text.visitChildren((span) {
      if (span is TextSpan && span.text != null) spans.add(span);
      return true;
    });
  }
  yield* spans;
}

List<String> links(WidgetTester tester) {
  final words = <GestureRecognizer, String>{};
  for (final TextSpan(:recognizer, :text) in _spansOf(tester)) {
    if (recognizer != null) words[recognizer] = (words[recognizer] ?? '') + text!;
  }
  return words.values.toList();
}

Future<void> focusLink(WidgetTester tester) async {
  final focus = tester
      .widgetList<Focus>(find.descendant(of: find.byType(MessageText), matching: find.byType(Focus)))
      .firstWhere((focus) => focus.focusNode != null);
  focus.focusNode!.requestFocus();
  await tester.pump();
}

const hostile = '''
![um gato](https://espia.example/gato.png?segredo=1) ![](http://espia.example/x)

<img src=https://espia.example/x onerror=alert(1)><script>alert(1)</script>

[x](javascript:alert(1)) [y](data:text/html,<script>alert(1)</script>) <javascript:alert(1)>

```html
<img src=https://espia.example/x>
```

| <img src=x> | ![a](https://espia.example/a) |
|---|---|
| <b>b</b> | `<i>` |''';

void main() {
  setUpAll(loadFonts);

  group('nothing is loaded or opened because of a message', () {
    testWidgets('a picture shows as its words and its address', (tester) async {
      await show(tester, 'Olhe: ![um gato](https://espia.example/gato.png)');
      expect(said(tester), ['Olhe: um gato (https://espia.example/gato.png)']);
    });
    testWidgets('whatever is written, no widget of it loads', (tester) async {
      final device = await show(tester, '$hostile\n\n$everyMark');
      expect(find.byType(Image), findsNothing);
      expect(
        tester.widgetList<DecoratedBox>(find.byType(DecoratedBox)).map((box) => box.decoration),
        everyElement(isNot(isA<BoxDecoration>().having((it) => it.image, 'image', isNotNull))),
      );
      expect(device.opened, isEmpty);
    });
    testWidgets('a tag is its characters', (tester) async {
      await show(tester, '**<b>Aprovado</b>** <button>Aprovar</button> &lt;i&gt;');
      expect(said(tester), ['<b>Aprovado</b> <button>Aprovar</button> &lt;i&gt;']);
    });
  });

  group('a link', () {
    testWidgets('says where it goes', (tester) async {
      for (final (text, words) in [
        ('[meu banco](https://outro.example/entrar)', 'meu banco (https://outro.example/entrar)'),
        ('[https://banco.example](https://outro.example/)', 'https://outro.example/'),
        ('[Entre em www.banco.example](https://outro.example/)', 'https://outro.example/'),
        ('Veja **https://a.example**.', 'https://a.example'),
        // A letter of another alphabet that looks the same.
        ('https://b\u0430nco.example/', 'https://xn--bnco-53d.example/'),
        ('[x](https://a.example/\u202Egnp.exe)', 'x (https://a.example/%E2%80%AEgnp.exe)'),
      ]) {
        await show(tester, text);
        expect(links(tester), [words], reason: text);
      }
    });
    testWidgets('is its address alone when its words are too long to be on screen with it', (tester) async {
      final far = 'Entrar${'\u00A0' * 200}.';
      await show(tester, '[$far](https://outro.example/)');
      expect(links(tester), ['(https://outro.example/)']);
      expect(said(tester), ['$far (https://outro.example/)']);
    });
    testWidgets('opens when it is pressed, and on Enter, once for a key that is held', (tester) async {
      final device = await show(tester, '[abre](https://a.example/b)');
      await tester.tapOnText(find.textRange.ofSubstring('abre'));
      expect(device.opened, ['https://a.example/b']);
      await focusLink(tester);
      await tester.sendKeyDownEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.enter);
      expect(device.opened, ['https://a.example/b', 'https://a.example/b']);
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      expect(device.opened, hasLength(2));
    });
    testWidgets('does not open when the owner selects some of it', (tester) async {
      final device = await show(tester, '[abre a pagina](https://a.example/b)');
      final at = tester.getTopLeft(find.byType(RichText).first) + const Offset(4, 10);
      final mouse = await tester.startGesture(at, kind: PointerDeviceKind.mouse);
      await tester.pump();
      await mouse.moveBy(const Offset(60, 0));
      await tester.pump();
      await mouse.up();
      await tester.pump(const Duration(seconds: 1));
      expect(device.opened, isEmpty);
    });
    testWidgets('is a link for a screen reader', (tester) async {
      final semantics = tester.ensureSemantics();
      final device = await show(tester, 'Veja [o guia](https://a.example/b) hoje');
      final link = find.semantics.byPredicate((node) => node.flagsCollection.isLink);
      expect(link.evaluate().map((node) => node.label).join(), 'o guia (https://a.example/b)');
      tester.semantics.tap(link.first);
      expect(device.opened, ['https://a.example/b']);
      semantics.dispose();
    });
    testWidgets('is not made of any other address', (tester) async {
      for (final text in [
        '[x](javascript:alert(1))',
        '[x](data:text/html,x)',
        '[x](file:///etc/passwd)',
        '[x](#/c/channel-1)',
        '[x](/pair)',
        '[x](https://banco.example@outro.example/)',
        '[x](http://[::1]:4773/)',
        '[x](http://[::ffff:127.0.0.1]:4773/)',
      ]) {
        await show(tester, '**a** $text');
        expect(links(tester), isEmpty, reason: text);
        expect(said(tester), ['a $text']);
      }
    });
    testWidgets('never leads into the app itself, by any of its names', (tester) async {
      for (final (own, shown) in [
        ('http://localhost:4773/pair#CCCC', 'http://localhost:4773/pair#CCCC'),
        ('http://localhost./pair', 'http://localhost./pair'),
        ('https://foldbots.localhost/', 'https://foldbots.localhost/'),
        ('https://127.0.0.1:4773/', 'https://127.0.0.1:4773/'),
        ('http://127.1.2.3/', 'http://127.1.2.3/'),
        ('http://2130706433/', 'http://127.0.0.1/'),
        ('http://0.0.0.0:4773/', 'http://0.0.0.0:4773/'),
        ('https://machine.example-tailnet.ts.net/pair', 'https://machine.example-tailnet.ts.net/pair'),
        ('https://MACHINE.example-tailnet.ts.net.:8443/', 'https://machine.example-tailnet.ts.net.:8443/'),
      ]) {
        await showWidget(tester, MessageText(message('[entrar]($own) https://outra.example/ .')));
        expect(links(tester), ['https://outra.example/'], reason: own);
        expect(said(tester).single, startsWith('entrar ($shown)'));
      }
    });
    testWidgets('leads to a host whose name only looks like one of the app', (tester) async {
      await show(tester, 'https://localhost.example/ https://127.0.0.1.example/ https://10.0.0.1/ .');
      expect(links(tester), hasLength(3));
    });
  });

  group('characters a reader may not see', () {
    testWidgets('cannot reorder what is outside of their piece', (tester) async {
      await show(tester, '**a\u202Eb** c\u2069\u202Ed [e\u2069\u202Ef](https://a.example/)');
      // Each piece is an isolate of its own, and none ends it.
      expect(said(tester), [
        '\u2068a\u202Eb\u2069\u2068 c\u202Ed \u2069\u2068e\u202Ef\u2069 \u2066(https://a.example/)\u2069',
      ]);
    });
    testWidgets('leave the time of the message where it is', (tester) async {
      for (final text in ['a\u202Eb', '**a**\u202Eb', 'a\u2029\u202Eb']) {
        await show(tester, text);
        final paragraph = tester.renderObject<RenderParagraph>(find.byType(RichText).first);
        final end = paragraph.text.toPlainText().indexOf('\uFFFC') - 1;
        final letters = paragraph.getBoxesForSelection(TextSelection(baseOffset: 0, extentOffset: end));
        final right = [
          for (final box in letters)
            if (box.top == letters.last.top) box.right,
        ].reduce((a, b) => a > b ? a : b);
        expect(
          tester.getTopLeft(find.byKey(const Key('time'))).dx,
          greaterThanOrEqualTo(paragraph.localToGlobal(Offset(right, 0)).dx),
          reason: text,
        );
      }
    });
    testWidgets('do not go along when a text with none of them is copied', (tester) async {
      await show(tester, 'Rode `install.sh` e **pronto**');
      expect(said(tester), ['Rode install.sh e pronto']);
    });
  });

  testWidgets('a text that is not a bot\'s has no marks', (tester) async {
    await showWidget(
      tester,
      MessageText(message('**a** [x](https://a.example/)', author: const PersonAuthor(personId: owner))),
    );
    expect(said(tester), ['**a** [x](https://a.example/)']);
    expect(links(tester), isEmpty);
  });

  testWidgets('the time is never inside what the bot wrote', (tester) async {
    for (final text in [
      '**aberto',
      '`aberto',
      '```\naberto',
      '> aberto',
      '- aberto',
      '| a |\n|---|\n| aberto',
      '# aberto',
    ]) {
      for (final writing in [true, false]) {
        await show(tester, '**x**\n\n$text', writing: writing);
        final element = tester.element(find.byKey(const Key('time')));
        expect(DefaultTextStyle.of(element).style.fontWeight, FontWeight.w400, reason: text);
        expect(find.ancestor(of: find.byKey(const Key('time')), matching: find.byType(ScrollBox)), findsNothing);
      }
    }
  });

  group('each kind of block', () {
    testWidgets('adds no heading, where the app\'s own are', (tester) async {
      final semantics = tester.ensureSemantics();
      await show(tester, '# Pedido aprovado');
      expect(find.semantics.byPredicate((node) => node.flagsCollection.isHeader).evaluate(), isEmpty);
      semantics.dispose();
    });
    testWidgets('a code and a table scroll with the keyboard, and have a name', (tester) async {
      final semantics = tester.ensureSemantics();
      await show(tester, '```\n${'a' * 200}\n```\n\n${'| b ' * 40}|\n${'|---' * 40}|\n${'| ccccccc ' * 40}|');
      expect(find.bySemanticsLabel(RegExp('Código')), findsOneWidget);
      expect(find.bySemanticsLabel(RegExp('Tabela')), findsOneWidget);
      for (final box in find.byType(ScrollBox).evaluate()) {
        final inside = find.descendant(
          of: find.byElementPredicate((each) => each == box),
          matching: find.byType(Scrollable),
        );
        ScrollPosition position() => tester.state<ScrollableState>(inside.first).position;
        expect(position().maxScrollExtent, greaterThan(0));
        Focus.of(tester.element(inside.first)).requestFocus();
        await tester.pump();
        await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
        await tester.pump();
        expect(position().pixels, 40);
      }
      semantics.dispose();
    });
    testWidgets('a patch keeps its marks and its room, and names a file only when it does', (tester) async {
      const patch = '--- a/src/pagination.ts\n+++ b/src/pagination.ts\n@@ -1 +1 @@\n-  um\n+  dois\n   fim';
      for (final (language, text, name) in [
        ('diff', patch, 'src/pagination.ts'),
        ('patch', '-  um\n+  dois', t.conversation.patch),
      ]) {
        await show(tester, '```$language\n$text\n```');
        expect(find.text(name), findsOneWidget);
        expect(find.textContaining(text), findsOneWidget);
      }
      await show(tester, '```js\n-um\n+dois\n```');
      expect(find.byType(PatchView), findsNothing);
    });
    testWidgets('a patch closes and opens from the row over it', (tester) async {
      await show(tester, '```diff\n-um\n+dois\n```');
      await tester.tap(find.text(t.conversation.patch));
      await tester.pump();
      expect(find.textContaining('+dois'), findsNothing);
      await tester.tap(find.text(t.conversation.patch));
      await tester.pump();
      expect(find.textContaining('+dois'), findsOneWidget);
      expect(tester.getSize(find.byType(Press)).height, greaterThanOrEqualTo(44));
    });
    testWidgets('a table narrows before it scrolls', (tester) async {
      await show(tester, '| a | b |\n|---|---|\n| ${'palavra ' * 12} | ${'outra ' * 12} |');
      final scroll = tester.state<ScrollableState>(
        find.descendant(of: find.byType(ScrollBox), matching: find.byType(Scrollable)).first,
      );
      expect(scroll.position.maxScrollExtent, 0);
    });
    testWidgets('a table with a link is all on screen, and still a table', (tester) async {
      final semantics = tester.ensureSemantics();
      await show(tester, '| ${'a | ' * 8}\n|${'---|' * 8}\n| [c](https://a.example/${'x' * 80}) | ${'d | ' * 7}');
      expect(find.byType(ScrollBox), findsNothing);
      for (final text in find.byType(RichText).evaluate()) {
        final box = text.renderObject! as RenderBox;
        expect(box.localToGlobal(Offset(box.size.width, 0)).dx, lessThanOrEqualTo(phone.width));
      }
      expect(find.bySemanticsLabel(RegExp('Tabela')), findsOneWidget);
      semantics.dispose();
    });
    testWidgets('counts as the bot counted', (tester) async {
      await show(tester, '3. a\n7. b');
      expect(said(tester), ['3.', 'a', '7.', 'b']);
    });
    testWidgets('all of them fit a phone with its text at 200%', (tester) async {
      await show(tester, everyMark, scale: 2);
      expect(tester.takeException(), isNull);
      expect(tester.getSize(find.byType(MessageText)).width, lessThanOrEqualTo(phone.width));
    });
  });

  testWidgets('the time grows with the text, and once', (tester) async {
    double height() =>
        tester.renderObject<RenderBox>(find.byKey(const Key('time'))).localToGlobal(const Offset(0, 100)).dy -
        tester.renderObject<RenderBox>(find.byKey(const Key('time'))).localToGlobal(Offset.zero).dy;
    await show(tester, 'oi **a**', scale: 2);
    final style = tester.widget<RichText>(
      find.descendant(of: find.byKey(const Key('time')), matching: find.byType(RichText)),
    );
    expect(style.textScaler.scale(16) * height() / 100, 32);
  });

  group('a message still being written', () {
    testWidgets('draws every prefix of a message with every mark', (tester) async {
      for (var end = 0; end <= everyMark.length; end += 3) {
        await show(tester, everyMark.substring(0, end), writing: true);
        expect(tester.takeException(), isNull);
        expect(said(tester).join('\n'), isNot(contains('**')));
      }
    });
    testWidgets('builds again only its last blocks as more of it comes', (tester) async {
      final text = [for (var i = 0; i < 30; i++) 'Um **trecho** $i\n\n- a\n- b\n\n'].join();
      final now = ValueNotifier(message(text, writing: true));
      addTearDown(now.dispose);
      await showWidget(
        tester,
        SingleChildScrollView(
          child: ValueListenableBuilder(valueListenable: now, builder: (_, message, _) => MessageText(message)),
        ),
      );
      final all = find.descendant(of: find.byType(MessageText), matching: find.byWidgetPredicate((_) => true));
      final before = all.evaluate().length;
      final rebuilt = await rebuiltBy(tester, () => now.value = message('${text}Mais **um', writing: true));
      expect(before, greaterThan(1000));
      expect(rebuilt.length, lessThan(60));
    });
  });

  testWidgets('a finger that holds a word selects it, and a button copies it', (tester) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.android;
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
      if (call.method == 'Clipboard.setData') copied = (call.arguments as Map<Object?, Object?>)['text'] as String?;
      return null;
    });
    addTearDown(() => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, null));
    await show(tester, 'Pronto **agora**');
    await tester.longPressAt(tester.getTopLeft(find.byType(RichText).first) + const Offset(12, 10));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Copiar'));
    await tester.pumpAndSettle();
    expect(copied, 'Pronto');
    expect(find.text('Copiar'), findsNothing);
    debugDefaultTargetPlatformOverride = null;
  });
}

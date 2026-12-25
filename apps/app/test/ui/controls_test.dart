import 'package:app/theme/theme.dart';
import 'package:app/ui/answer.dart';
import 'package:app/ui/card.dart';
import 'package:app/ui/icon.dart';
import 'package:app/ui/notice.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/shared_width.dart';
import 'package:app/ui/still.dart';
import 'package:app/ui/strip.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

void main() {
  setUpAll(loadFonts);

  group('children that share a line', () {
    Future<List<Rect>> laid(WidgetTester tester, double width, List<Widget> children) async {
      await showWidget(
        tester,
        SizedBox(
          width: width,
          child: SharedWidth(gap: 10, lineGap: 4, children: children),
        ),
      );
      final origin = tester.getTopLeft(find.byType(SharedWidth));
      return [for (var i = 0; i < children.length; i++) tester.getRect(find.byKey(ValueKey(i))).shift(-origin)];
    }

    Widget box(int i, double width, [double height = 20]) => SizedBox(key: ValueKey(i), width: width, height: height);

    testWidgets('take what is left of it in equal parts, and are as tall as the tallest', (tester) async {
      expect(await laid(tester, 210, [box(0, 50), box(1, 90, 40)]), const [
        Rect.fromLTWH(0, 0, 80, 40),
        Rect.fromLTWH(90, 0, 120, 40),
      ]);
    });
    testWidgets('go to the next line when they do not fit', (tester) async {
      expect(await laid(tester, 140, [box(0, 60), box(1, 90)]), const [
        Rect.fromLTWH(0, 0, 140, 20),
        Rect.fromLTWH(0, 24, 140, 20),
      ]);
    });
    testWidgets('take the parts that they say', (tester) async {
      expect(await laid(tester, 300, [Share(from: 100, child: box(0, 5)), Share(of: 0, child: box(1, 60))]), const [
        Rect.fromLTWH(0, 0, 230, 20),
        Rect.fromLTWH(240, 0, 60, 20),
      ]);
    });
  });

  group('a card', () {
    testWidgets('has its sentence as a heading, and gives it the focus', (tester) async {
      final semantics = tester.ensureSemantics();
      await showWidget(
        tester,
        const PaperCard(icon: Pic.stop, head: 'Convite', says: 'Entre com o seu link', focused: true),
      );
      await tester.pump();
      expect(
        tester.getSemantics(find.text('Entre com o seu link')),
        matchesSemantics(
          label: 'Entre com o seu link',
          isHeader: true,
          isFocusable: true,
          isFocused: true,
          hasFocusAction: true,
        ),
      );
      semantics.dispose();
    });
  });

  group('a text to take elsewhere', () {
    List<String> clipboard(WidgetTester tester, {bool works = true}) {
      final copied = <String>[];
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method != 'Clipboard.setData') return null;
        if (!works) throw PlatformException(code: 'no');
        copied.add((call.arguments as Map<Object?, Object?>)['text']! as String);
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(SystemChannels.platform, null));
      return copied;
    }

    testWidgets('is copied whole, and the page says so', (tester) async {
      final copied = clipboard(tester);
      await showWidget(tester, const CopyBox(text: 'lume…', value: 'lume.example/abc', copied: 'Link copiado'));
      await tester.tap(find.text(t.copy.copy));
      await tester.pump();
      expect(copied, ['lume.example/abc']);
      expect(find.text('Link copiado'), findsOneWidget);
      expect(find.text(t.copy.copied), findsOneWidget);
      await tester.pump(const Duration(seconds: 4));
      expect(find.text(t.copy.copy), findsOneWidget);
    });
    testWidgets('that the device does not take says that', (tester) async {
      clipboard(tester, works: false);
      await showWidget(tester, const CopyBox(text: 'a', copied: 'Link copiado'));
      await tester.tap(find.text(t.copy.copy));
      await tester.pump();
      expect(find.text(t.copy.failed), findsOneWidget);
      expect(find.text('Link copiado'), findsNothing);
      await tester.pump(const Duration(seconds: 4));
    });
  });

  group('the connection', () {
    ClientState with_(ConnectionStatus status) => space([bot('Nina')]).copyWith(status: status);

    testWidgets('says nothing while it is there, and says when it is lost', (tester) async {
      final client = FakeClient(with_(ConnectionStatus.live));
      await showWidget(tester, const ConnectionBanner(), client: client);
      expect(find.byType(NoticeSheet), findsNothing);
      client.put(with_(ConnectionStatus.offline));
      await tester.pump();
      expect(find.text(t.app.reconnecting), findsOneWidget);
    });
    testWidgets('is said once on the list, and once over a page on a phone', (tester) async {
      final client = FakeClient(with_(ConnectionStatus.offline));
      await showApp(tester, client: client);
      expect(find.text(t.app.reconnecting), findsOneWidget);
      await tester.tap(find.bySemanticsLabel(t.places.label).first);
      await tester.pumpAndSettle();
      await tester.tap(find.bySemanticsLabel(t.places.settings).first);
      await tester.pumpAndSettle();
      expect(find.text(t.app.reconnecting), findsOneWidget);
    });
  });

  testWidgets('an answer to a strip counts only once it was there to be read', (tester) async {
    var done = 0;
    await showWidget(
      tester,
      Strip(
        label: 'Aviso',
        about: 'a',
        says: 'Um aparelho entrou',
        under: 'hoje',
        answers: [(says: 'Fui eu', onPress: () => done++), (says: 'Não fui eu', onPress: () {})],
      ),
    );
    await tester.tap(find.text('Fui eu'));
    expect(done, 0);
    await tester.pump();
    await tester.pump(answerGuard);
    await tester.tap(find.text('Fui eu'));
    expect(done, 1);
    await tester.pump(const Duration(seconds: 4));
  });

  testWidgets('every control has room for a finger, and fits a phone with its text at 200%', (tester) async {
    await showWidget(
      tester,
      SingleChildScrollView(
        child: Column(
          children: [
            PaperCard(
              icon: Pic.stop,
              head: 'Um aviso comprido o bastante',
              says: 'Uma pergunta que ocupa mais de uma linha na tela',
              children: [
                const Trouble('Não deu certo desta vez, e a frase é longa'),
                const CopyBox(text: 'https://machine.example-tailnet.ts.net/pair', copied: ''),
                AnswerButton('Continuar mesmo assim', onPress: () {}),
              ],
            ),
            Strip(
              label: 'Aviso',
              about: 'a',
              says: 'Um aparelho entrou no espaço',
              under: 'hoje, 10:26, por outro aparelho',
              answers: [(says: 'Fui eu', onPress: () {}), (says: 'Não fui eu', onPress: () {})],
            ),
          ],
        ),
      ),
      textScale: 2,
    );
    expect(tester.takeException(), isNull);
    for (final button in tester.widgetList(find.byType(Press))) {
      final size = tester.getSize(find.byWidget(button));
      expect(size.height, greaterThanOrEqualTo(Sizes.touch));
      expect(size.width, greaterThanOrEqualTo(Sizes.touch));
    }
  });
}

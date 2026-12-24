import 'dart:ui' show GestureSettings;

import 'package:app/routes/route.dart';
import 'package:app/screens/home/search_field.dart';
import 'package:app/screens/talk/answers.dart';
import 'package:app/screens/talk/composer.dart';
import 'package:app/ui/keyboard.dart';
import 'package:app/ui/line_field.dart';
import 'package:app/ui/press.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';

import 'app_kit.dart';
import 'screens/bots_kit.dart';
import 'screens/talk/talk_kit.dart'
    show bento, composerField, inField, isInField, openTalk, postedIn, press, push, selectedInField, t;

/// A tap outside a field closes the keyboard of a phone, on every page, and does what it does.
void main() {
  setUpAll(loadFonts);
  const phones = TargetPlatformVariant({TargetPlatform.iOS, TargetPlatform.android});
  const tall = 336.0;

  /// The keyboard is on screen while a field has it. As on a phone, it comes and goes over some frames.
  Future<void> follow(WidgetTester tester) async {
    await tester.pump();
    final (from, to) = (tester.view.viewInsets.bottom, isWriting() ? tall : 0.0);
    for (var step = 1; step <= 4; step++) {
      tester.view.viewInsets = FakeViewPadding(bottom: from + (to - from) * step / 4);
      await tester.pump(const Duration(milliseconds: 60));
    }
    await tester.pumpAndSettle();
  }

  Future<void> tapOn(WidgetTester tester, Finder finder) async {
    await tester.tap(finder);
    await follow(tester);
  }

  Future<Served> open(WidgetTester tester, AppRoute at, {ClientState? state}) async {
    final served = Served(state ?? oficina());
    await showApp(tester, client: served.client, at: at.hash);
    await settle(tester, served);
    return served;
  }

  final sends = button('Enviar mensagem');
  final edit = EditBotRoute(EditPart.all, botNamed('Íris'));

  Future<void> writeJob(WidgetTester tester) async {
    await tester.write('Função', 'Avisos');
    await follow(tester);
    await tester.armed();
    expect(isWriting(), isTrue);
  }

  group('on the page of a new bot', () {
    testWidgets('a tap on what does nothing closes it, and what was written stays', (tester) async {
      await open(tester, FixedRoute.newBot);
      await tester.write('Nome', 'Nuno');
      await follow(tester);
      expect(isWriting(), isTrue);
      await tapOn(tester, find.text('Novo bot').hitTestable().first);
      expect(isWriting(), isFalse);
      expect(tester.testTextInput.isVisible, isFalse);
      expect(writtenIn(tester, 'Nome'), 'Nuno');
    }, variant: phones);

    testWidgets('a tap on a button closes it and presses the button', (tester) async {
      await open(tester, FixedRoute.newBot);
      await tester.write('Nome', 'Nuno');
      final row = button(RegExp('^Como trabalha'));
      await tester.ensureVisible(row);
      await tester.pumpAndSettle();
      await tester.tap(row);
      await tester.pumpAndSettle();
      expect(isWriting(), isFalse);
      expect(isOpen(tester, RegExp('^Como trabalha')), isTrue);
    }, variant: phones);

    testWidgets('a scroll leaves it, there and back too', (tester) async {
      await open(tester, FixedRoute.newBot);
      await tester.write('Nome', 'Nuno');
      await follow(tester);
      final finger = await tester.startGesture(tester.getCenter(find.text('Novo bot').hitTestable().first));
      await finger.moveBy(const Offset(0, -60));
      await finger.moveBy(const Offset(0, 60));
      await finger.up();
      await follow(tester);
      expect(isWriting(), isTrue);
    }, variant: phones);

    testWidgets('a scroll as short as the device takes for one leaves it', (tester) async {
      tester.view.gestureSettings = const GestureSettings(physicalTouchSlop: 8);
      await open(tester, FixedRoute.newBot);
      await tester.write('Nome', 'Nuno');
      await follow(tester);
      final finger = await tester.startGesture(tester.getCenter(find.text('Novo bot').hitTestable().first));
      await finger.moveBy(const Offset(0, -12));
      await finger.up();
      await follow(tester);
      expect(isWriting(), isTrue);
    }, variant: phones);

    testWidgets('a tap that stops a page still moving leaves it, and the next one closes it', (tester) async {
      await open(tester, FixedRoute.newBot);
      await tester.write('Nome', 'Nuno');
      await follow(tester);
      final page = find.ancestor(of: field('Nome'), matching: find.byType(Scrollable)).last;
      final position = tester.state<ScrollableState>(page).position;
      final place = tester.getTopLeft(page) + const Offset(6, 60);
      await tester.flingFrom(place + const Offset(0, 60), const Offset(0, -60), 900);
      await tester.pump(const Duration(milliseconds: 30));
      expect(position.isScrollingNotifier.value, isTrue);
      await tester.tapAt(place);
      await tester.pump();
      expect(position.isScrollingNotifier.value, isFalse);
      expect(isWriting(), isTrue);
      await tester.tapAt(place);
      await tester.pump();
      expect(isWriting(), isFalse);
    }, variant: phones);

    testWidgets("a screen reader's tap on a button closes it and presses the button", (tester) async {
      await open(tester, FixedRoute.newBot);
      await tester.write('Nome', 'Nuno');
      final row = button(RegExp('^Como trabalha'));
      await tester.ensureVisible(row);
      await tester.pumpAndSettle();
      final node = tester.getSemantics(row);
      // As the platform says it: the regions of the fields hear it first.
      tester.platformDispatcher.onSemanticsActionEvent!(
        SemanticsActionEvent(type: SemanticsAction.tap, nodeId: node.id, viewId: tester.view.viewId),
      );
      await tester.pumpAndSettle();
      expect(isWriting(), isFalse);
      expect(isOpen(tester, RegExp('^Como trabalha')), isTrue);
    }, variant: phones);
  });

  group('the field itself is not outside:', () {
    testWidgets('its edge and its name leave the keyboard', (tester) async {
      await open(tester, edit);
      await writeJob(tester);
      final box = tester.getRect(find.ancestor(of: field('Função'), matching: find.byType(ConstrainedBox)).first);
      await tester.tapAt(box.centerLeft + const Offset(4, 0));
      await follow(tester);
      expect(isWriting(), isTrue);
      await tapOn(tester, find.descendant(of: find.byType(LineField), matching: find.text('Função')).first);
      expect(isWriting(), isTrue);
      expect(tester.testTextInput.isVisible, isTrue);
    }, variant: phones);

    testWidgets('the line under the search leaves the keyboard', (tester) async {
      await showApp(tester, client: bento());
      await tester.tap(find.bySemanticsLabel(t.home.openSearch));
      await tester.pumpAndSettle();
      expect(isWriting(), isTrue);
      final ground = find.descendant(of: find.byType(SearchField), matching: find.byType(FieldGround));
      await tester.tapAt(tester.getRect(ground).bottomCenter - const Offset(0, 2));
      await tester.pumpAndSettle();
      expect(isWriting(), isTrue);
    }, variant: phones);

    testWidgets('the edge of a note leaves the keyboard', (tester) async {
      await openTalk(tester, bento(requests: [push()]));
      await press(tester, 'Negar com um recado');
      expect(isWriting(), isTrue);
      final ground = find.byType(OwnWords);
      await tester.tapAt(tester.getRect(ground).topLeft + const Offset(5, 20));
      await tester.pumpAndSettle();
      expect(isWriting(), isTrue);
    }, variant: phones);

    testWidgets('a tap on another field goes there', (tester) async {
      await open(tester, edit);
      await writeJob(tester);
      await tapOn(tester, field('Nome'));
      expect(isFocused(tester, field('Nome')), isTrue);
    }, variant: phones);
  });

  group('on the page that edits a bot', () {
    testWidgets('one tap on Salvar closes it and saves', (tester) async {
      final served = await open(tester, edit);
      await writeJob(tester);
      await tapOn(tester, button('Salvar'));
      expect(isWriting(), isFalse);
      expect(served.client.commandsOf<EditBot>().single.job, 'Avisos');
    }, variant: phones);

    // The button is over the keyboard, and a question whose button moves is taken back.
    testWidgets('a button that asks first keeps it until the answer', (tester) async {
      await open(tester, edit);
      await writeJob(tester);
      await tapOn(tester, button('Descartar'));
      expect(button('Confirmar: descartar'), findsOneWidget);
      expect(isWriting(), isTrue);
      await tester.armed();
      await tapOn(tester, button('Confirmar: descartar'));
      expect(isWriting(), isFalse);
      expect(writtenIn(tester, 'Função'), 'Alertas');
      await tester.hushed();
    }, variant: phones);
  });

  group('in a conversation', () {
    Future<void> writes(WidgetTester tester) async {
      await tester.showKeyboard(composerField);
      await tester.enterText(composerField, 'Oi, Bento');
      await follow(tester);
      expect(isInField(tester), isTrue);
    }

    testWidgets('a tap on the messages closes it, and the draft and its caret stay', (tester) async {
      await showApp(tester, client: bento(), at: '#/c/c1');
      await writes(tester);
      final caret = selectedInField(tester);
      await tapOn(tester, find.textContaining('O que vamos fazer', findRichText: true).first);
      expect(isInField(tester), isFalse);
      expect(inField(tester), 'Oi, Bento');
      expect(selectedInField(tester), caret);
    }, variant: phones);

    testWidgets('a tap beside the messages closes it too', (tester) async {
      await showApp(tester, client: bento(), at: '#/c/c1');
      await writes(tester);
      await tester.tapAt(tester.getTopRight(find.byType(Composer)) - const Offset(8, 60));
      await follow(tester);
      expect(isInField(tester), isFalse);
      expect(inField(tester), 'Oi, Bento');
    }, variant: phones);

    testWidgets('the button that sends keeps it', (tester) async {
      final client = bento();
      await showApp(tester, client: client, at: '#/c/c1');
      await writes(tester);
      await tapOn(tester, sends);
      expect(postedIn(client), ['Oi, Bento']);
      expect(isInField(tester), isTrue);
      // It has nothing to send now, and is no less of the field.
      final box = tester.getRect(find.byType(Composer));
      await tester.tapAt(box.bottomRight - const Offset(24, 24));
      await follow(tester);
      expect(isInField(tester), isTrue);
    }, variant: phones);
  });

  group('with a mouse', () {
    testWidgets('a press outside takes the focus as it goes down', (tester) async {
      await open(tester, FixedRoute.newBot);
      await tester.write('Nome', 'Nuno');
      final mouse = await tester.startGesture(
        tester.getCenter(find.text('Novo bot').hitTestable().first),
        kind: PointerDeviceKind.mouse,
      );
      await tester.pump();
      expect(isWriting(), isFalse);
      await mouse.up();
    }, variant: const TargetPlatformVariant({TargetPlatform.iOS, TargetPlatform.macOS}));

    testWidgets('the button that sends takes the focus', (tester) async {
      final client = bento();
      await showApp(tester, client: client, at: '#/c/c1');
      await tester.showKeyboard(composerField);
      await tester.enterText(composerField, 'Oi, Bento');
      await tester.pumpAndSettle();
      await tester.tap(sends, kind: PointerDeviceKind.mouse);
      await tester.pumpAndSettle();
      expect(postedIn(client), ['Oi, Bento']);
      expect(isInField(tester), isFalse);
    }, variant: TargetPlatformVariant.only(TargetPlatform.macOS));
  });
}

import 'dart:async';
import 'dart:io';

import 'package:app/app.dart';
import 'package:app/platform/safe/safe_place.dart';
import 'package:app/platform/service_native.dart';
import 'package:app/platform/start_native.dart' as start_native;
import 'package:app/routes/history_memory.dart';
import 'package:app/screens/entry/with_link_native.dart';
import 'package:app/screens/table.dart';
import 'package:app/screens/way_in/letters.dart';
import 'package:app/screens/way_in/link_letter.dart';
import 'package:app/screens/way_in/native_app.dart';
import 'package:app/screens/way_in/way_scope.dart';
import 'package:app/words/native_pt_br.dart';
import 'package:app/words/words.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';
import '../platform/memory_place.dart';
import '../platform/nobody.dart';

/// How an app with no page to tell it the address takes a link, as the owner reads it.
const _n = nativeWords;
final _code = 'C' * 22;
final _good = 'https://machine.example-tailnet.ts.net/pair#$_code';

void main() {
  setUpAll(loadFonts);

  /// What the owner went on with.
  final used = <PairingLink>[];
  setUp(used.clear);

  void copied(WidgetTester tester, String? text) =>
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        if (call.method == 'Clipboard.getData') return text == null ? null : {'text': text};
        return null;
      });

  Future<void> showLetter(WidgetTester tester) => showWidget(
    tester,
    SingleChildScrollView(
      child: LinkLetter(onUse: used.add, typed: TypedLink()),
    ),
  );

  /// While the app tries to connect something always moves.
  Future<void> settle(WidgetTester tester) async {
    for (var i = 0; i < 10; i++) {
      await tester.pump(const Duration(milliseconds: 50));
    }
  }

  Future<WayIn> start(
    WidgetTester tester,
    MemoryPlace place, {
    TestDevice? device,
    double textScale = 1,
    bool settles = true,
    bool disposes = true,
  }) async {
    resize(tester, phone);
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.runAsync(() => everyPart.map((part) => part.fetch()).wait);
    final on = device ?? TestDevice();
    final way = WayIn(on, place, name: 'FoldBots no iPhone');
    addTearDown(() {
      if (disposes) way.dispose();
    });
    await tester.pumpWidget(NativeApp(way: way, device: on, history: () => MemoryHistory('#/')));
    expect(find.text(t.app.connecting), findsOneWidget, reason: 'the first frame waits for nothing');
    expect(place.asked, isEmpty);
    await way.start();
    settles ? await tester.pumpAndSettle() : await settle(tester);
    return way;
  }

  testWidgets('the first frame of the app waits for no safe place', (tester) async {
    resize(tester, phone);
    final place = MemoryPlace()..waits = Completer();
    unawaited(start_native.start(device: TestDevice(), place: place));
    await tester.pump();
    expect(find.text(t.app.connecting), findsOneWidget);
    expect(place.asked, ['read'], reason: 'it was asked, and did not answer yet');
    place.waits!.complete();
    await tester.pumpAndSettle();
    expect(find.byType(LinkLetter), findsOneWidget);
  });

  testWidgets('a pasted link says where it leads, and only a press goes on', (tester) async {
    copied(tester, ' $_good\n');
    await showLetter(tester);
    await tester.tap(find.text(_n.pasteButton));
    await tester.pumpAndSettle();
    expect(find.text('machine.example-tailnet.ts.net'), findsOneWidget);
    expect(find.text(_n.onlyYours), findsOneWidget);
    expect(used, isEmpty);
    await tester.tap(find.text(_n.goOn));
    expect(used.single.service, Uri.parse('https://machine.example-tailnet.ts.net'));
    expect(used.single.link.code, _code);
  });

  testWidgets('a typed one goes on by Enter too, and its port is part of the address', (tester) async {
    await showLetter(tester);
    await tester.enterText(find.byType(EditableText), 'https://machine.example-tailnet.ts.net:8443/pair#$_code');
    await tester.pump();
    expect(find.text('machine.example-tailnet.ts.net:8443'), findsOneWidget);
    await tester.testTextInput.receiveAction(TextInputAction.go);
    expect(used, hasLength(1));
  });

  testWidgets('what is no link goes nowhere, and says so', (tester) async {
    await showLetter(tester);
    for (final text in [
      '',
      'oi',
      'http://machine.example-tailnet.ts.net/pair#$_code',
      'https://machine.example-tailnet.ts.net/pair',
      'https://machine.example-tailnet.ts.net@bad.example/pair#$_code',
      'https://machine.example-tailnet.ts.net/other#$_code',
    ]) {
      await tester.enterText(find.byType(EditableText), text);
      await tester.pump();
      expect(find.text(_n.leadsTo), findsNothing, reason: text);
      await tester.tap(find.text(_n.goOn));
      await tester.pump();
      expect(find.text(_n.notALink), findsOneWidget, reason: text);
    }
    expect(used, isEmpty);
  });

  testWidgets('with nothing copied it says so', (tester) async {
    copied(tester, null);
    await showLetter(tester);
    await tester.tap(find.text(_n.pasteButton));
    await tester.pump();
    expect(find.text(_n.nothingToPaste), findsOneWidget);
    await tester.pumpAndSettle(const Duration(seconds: 5));
  });

  testWidgets('a new device is told how to get a link, with the place for it', (tester) async {
    await start(tester, MemoryPlace());
    expect(find.text(t.entry.refused(EntryRefusalKnown.notPaired).says), findsOneWidget);
    expect(find.byType(LinkLetter), findsOneWidget);
    expect(find.byType(NoPlaceLetter), findsNothing);
  });

  testWidgets('one with no safe place says so before the link is used', (tester) async {
    await start(tester, MemoryPlace()..readFails = SafeTrouble.noPlace);
    expect(find.text(_n.noPlaceSays), findsOneWidget);
    expect(find.byType(LinkLetter), findsOneWidget);
  });

  testWidgets('one that turns out to have none says so before the owner names the device', (tester) async {
    final way = await start(tester, MemoryPlace()..writeFails = SafeTrouble.noPlace);
    expect(find.text(_n.noPlaceSays), findsNothing);
    await tester.runAsync(() => way.use(readPairingLink(_good)!));
    await tester.pump();
    expect(find.text(_n.noPlaceSays), findsOneWidget);
    expect(find.text(_n.noPlaceHint), findsOneWidget);
    await tester.tap(find.text(_n.goOn));
    await tester.pump();
    expect(find.text(_n.noPlaceSays), findsNothing);
    expect(way.now, isA<WayOpen>());
  });

  testWidgets('a place that did not open can be tried again, and nothing else', (tester) async {
    final place = MemoryPlace()..readFails = SafeTrouble.shut;
    await start(tester, place, device: TestDevice({WayIn.serviceKey: 'https://machine.example-tailnet.ts.net'}));
    expect(find.text(_n.shutSays), findsOneWidget);
    expect(find.byType(LinkLetter), findsNothing);
    place.readFails = null;
    await tester.tap(find.text(t.entry.tryAgain));
    await tester.pumpAndSettle();
    expect(find.byType(LinkLetter), findsOneWidget, reason: 'it opened, and had nothing');
  });

  testWidgets('where the link leads is in sight over the keyboard, which can go on too', (tester) async {
    copied(tester, _good);
    await start(tester, MemoryPlace());
    const keyboard = 336.0;
    void inSight(String when) {
      for (final said in ['machine.example-tailnet.ts.net', _n.onlyYours, _n.goOn]) {
        expect(tester.getRect(find.text(said)).bottom, lessThan(phone.height - keyboard), reason: '$when: $said');
        expect(tester.getRect(find.text(said)).top, greaterThan(0), reason: '$when: $said');
      }
    }

    void open() => tester.view.viewInsets = FakeViewPadding(bottom: keyboard * tester.view.devicePixelRatio);
    addTearDown(tester.view.resetViewInsets);
    open();
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(EditableText), _good);
    await tester.pumpAndSettle();
    inSight('typed');
    tester.view.resetViewInsets();
    await tester.pumpAndSettle();
    open();
    await tester.pumpAndSettle();
    inSight('the keyboard came after');
  });

  testWidgets('nothing is cut at twice the size of the text', (tester) async {
    await start(tester, MemoryPlace()..readFails = SafeTrouble.noPlace, textScale: 2);
    await tester.enterText(find.byType(EditableText), _good);
    await tester.pump();
    expect(tester.takeException(), isNull);
  });

  group('what the owner is writing while the app tries again and again', () {
    ClientState at(ConnectionStatus status, [Entry? entry]) => ClientState(status: status, entry: entry);

    Future<FakeClient> show(WidgetTester tester, {bool wasIn = false}) async {
      resize(tester, phone);
      await tester.runAsync(() => everyPart.map((part) => part.fetch()).wait);
      final client = FakeClient(at(ConnectionStatus.offline));
      await tester.pumpWidget(
        WayScope(
          use: used.add,
          typed: TypedLink(),
          wasIn: wasIn,
          child: FoldBotsApp(client: client, history: MemoryHistory('#/'), device: TestDevice()),
        ),
      );
      await tester.pump();
      return client;
    }

    String written(WidgetTester tester) => tester.widget<EditableText>(find.byType(EditableText)).controller.text;

    testWidgets('stays, with the focus in it', (tester) async {
      final client = await show(tester);
      await tester.enterText(find.byType(EditableText), 'half a link');
      for (final status in [ConnectionStatus.connecting, ConnectionStatus.offline, ConnectionStatus.connecting]) {
        client.put(at(status));
        await tester.pump();
        expect(written(tester), 'half a link', reason: '$status');
        expect(tester.widget<EditableText>(find.byType(EditableText)).focusNode.hasFocus, isTrue, reason: '$status');
      }
    });

    testWidgets('is there again after a page that has no field', (tester) async {
      final client = await show(tester);
      await tester.enterText(find.byType(EditableText), 'half a link');
      client.put(at(ConnectionStatus.connecting, const EntryNaming('FoldBots no iPhone')));
      await tester.pump();
      expect(find.byType(LinkLetter), findsNothing);
      client.put(at(ConnectionStatus.offline));
      await tester.pump();
      expect(written(tester), 'half a link');
    });

    testWidgets('is nothing: then it says that it is connecting, as before', (tester) async {
      final client = await show(tester);
      client.put(at(ConnectionStatus.connecting));
      await tester.pump();
      expect(find.text(t.app.connecting), findsOneWidget);
      expect(find.byType(LinkLetter), findsNothing);
    });

    testWidgets('is gone once it is used', (tester) async {
      final client = await show(tester);
      await tester.enterText(find.byType(EditableText), _good);
      await tester.pump();
      await tester.testTextInput.receiveAction(TextInputAction.go);
      expect(used, hasLength(1));
      client.put(at(ConnectionStatus.connecting));
      await tester.pump();
      expect(find.byType(LinkLetter), findsNothing);
    });
  });

  group('a device that was in, with no connection', () {
    const origin = 'https://machine.example-tailnet.ts.net';
    const other = 'https://other.example-tailnet.ts.net';
    final login = '{"key":"${'k' * 64}","token":"${'t' * 43}"}';

    late HttpOverrides? before;
    setUp(() {
      before = HttpOverrides.current;
      HttpOverrides.global = Nobody([]);
    });
    tearDown(() => HttpOverrides.global = before);

    Future<(WayIn, TestDevice, MemoryPlace)> away(
      WidgetTester tester, {
      double textScale = 1,
      bool disposes = true,
    }) async {
      final device = TestDevice({WayIn.serviceKey: origin});
      final place = MemoryPlace()..texts[origin] = login;
      final way = await start(tester, place, device: device, textScale: textScale, settles: false, disposes: disposes);
      return (way, device, place);
    }

    String written(WidgetTester tester) => tester.widget<EditableText>(find.byType(EditableText)).controller.text;

    testWidgets('opens the place of a link by the button, and goes back with nothing changed', (tester) async {
      final (way, device, place) = await away(tester);
      expect(find.text(t.entry.noContact.head), findsOneWidget);
      expect(find.byType(LinkLetter), findsNothing);
      final client = (way.now as WayOpen).client;
      final (kept, texts) = ({...device.kept}, {...place.texts});
      await tester.tap(find.text(_n.anotherLink));
      await settle(tester);
      expect(find.byType(LinkLetter), findsOneWidget);
      await tester.enterText(find.byType(EditableText), 'half a link');
      await tester.pump(const Duration(minutes: 2));
      expect(written(tester), 'half a link', reason: 'the app tried again behind it');
      await tester.tap(find.text(t.newBot.back));
      await settle(tester);
      expect(find.byType(LinkLetter), findsNothing);
      expect((way.now as WayOpen).client, same(client));
      expect([device.kept, place.texts], [kept, texts]);

      way.askForLink();
      await settle(tester);
      expect(written(tester), 'half a link');
    });

    testWidgets("goes back by Escape and by the device's back, which then leaves the app again", (tester) async {
      final (way, _, _) = await away(tester);
      way.askForLink();
      await settle(tester);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester);
      expect(way.asksForLink, isFalse);
      way.askForLink();
      await settle(tester);
      expect(await tester.binding.handlePopRoute(), isTrue);
      await settle(tester);
      expect(way.asksForLink, isFalse);
      expect(await tester.binding.handlePopRoute(), isFalse);
    });

    testWidgets('can go back from a link that leads nowhere', (tester) async {
      final (way, device, place) = await away(tester);
      await tester.tap(find.text(_n.anotherLink));
      await settle(tester);
      await tester.enterText(find.byType(EditableText), '$other/pair#$_code');
      await tester.testTextInput.receiveAction(TextInputAction.go);
      await settle(tester);
      expect((way.now as WayOpen).client.origin, other);
      expect(find.text(_n.anotherLink), findsNothing);
      await tester.ensureVisible(find.text(t.newBot.back));
      await tester.tap(find.text(t.newBot.back));
      await settle(tester);
      expect((way.now as WayOpen).client.origin, origin);
      expect(find.text(_n.anotherLink), findsOneWidget);
      expect(place.texts, {origin: login});
      expect(device.kept, {WayIn.serviceKey: origin});
    });

    testWidgets('keeps both ways in sight while it tries again a computer that never answers', (tester) async {
      HttpOverrides.global = Nobody([], hangs: true);
      final (way, _, _) = await away(tester, disposes: false);
      expect(find.text(t.app.connecting), findsOneWidget, reason: 'the first time, nothing is known yet');
      Future<void> staysInSight(String button) async {
        // The question at the door has its time, and then the connection.
        await tester.pump(const Duration(seconds: 15));
        await tester.pump(const Duration(seconds: 15));
        await tester.pump();
        for (var i = 0; i < 120; i++) {
          expect(find.text(button), findsOneWidget, reason: '$button, ${i / 2} s after the first try');
          expect(find.text(t.entry.noContact.says), findsOneWidget);
          await tester.pump(const Duration(milliseconds: 500));
        }
      }

      await staysInSight(_n.anotherLink);
      way.askForLink();
      await settle(tester);
      way.leaveLink();
      await settle(tester);
      expect(find.text(_n.anotherLink), findsOneWidget, reason: 'back from the page of the link');
      await way.use(readPairingLink('$other/pair#$_code')!);
      await tester.pump();
      await staysInSight(t.newBot.back);
      // Its timers go with it.
      await tester.pumpWidget(const SizedBox());
      way.dispose();
    });

    testWidgets('can go back when the safe place does not take the new link', (tester) async {
      final (way, _, place) = await away(tester);
      place.writeFails = SafeTrouble.shut;
      await way.use(readPairingLink('$other/pair#$_code')!);
      await settle(tester);
      expect(find.text(_n.shutSays), findsOneWidget);
      await tester.tap(find.text(t.newBot.back));
      await settle(tester);
      expect((way.now as WayOpen).client.origin, origin);
    });

    testWidgets('has nothing cut at twice the size of the text', (tester) async {
      final (way, _, _) = await away(tester, textScale: 2);
      expect(tester.takeException(), isNull);
      way.askForLink();
      await settle(tester);
      expect(tester.takeException(), isNull);
    });
  });

  testWidgets('a new device has no button for another link, and nowhere to go back to', (tester) async {
    final way = await start(tester, MemoryPlace());
    expect(find.text(t.newBot.back), findsNothing);
    await way.use(readPairingLink(_good)!);
    await settle(tester);
    expect(find.byType(LinkLetter), findsOneWidget);
    expect(find.text(_n.anotherLink), findsNothing);
    expect(find.text(t.newBot.back), findsNothing);
  });

  testWidgets('the name of the device can be given up, until it is entering', (tester) async {
    resize(tester, phone);
    await tester.runAsync(() => everyPart.map((part) => part.fetch()).wait);
    var backs = 0;
    final client = FakeClient(
      const ClientState(status: ConnectionStatus.offline, entry: EntryNaming('FoldBots no iPhone')),
    );
    await tester.pumpWidget(
      WayScope(
        use: used.add,
        typed: TypedLink(),
        wasIn: false,
        canGoBack: () => true,
        goBack: () => backs++,
        child: FoldBotsApp(client: client, history: MemoryHistory('#/'), device: TestDevice()),
      ),
    );
    await tester.pump();
    await tester.enterText(find.byType(EditableText), 'iPhone da Lia');
    await tester.tap(find.text(t.newBot.back));
    expect(backs, 1);
    client.put(client.state.copyWith(entry: (const EntryPairing('iPhone da Lia'),)));
    await tester.pump();
    expect(find.text(t.newBot.back), findsNothing, reason: 'the link may be used by now');
    expect(tester.widget<EditableText>(find.byType(EditableText)).controller.text, 'iPhone da Lia');
  });

  group('the door of the app', () {
    Future<void> door(WidgetTester tester, EntryBarred? barred, {bool wasIn = false}) => showWidget(
      tester,
      WayScope(
        use: used.add,
        typed: TypedLink(),
        wasIn: wasIn,
        child: Builder(
          builder: (context) => SingleChildScrollView(child: withLink(context, const Text('letter'), barred: barred)),
        ),
      ),
    );
    EntryBarred by(Barred why) => EntryBarred(why, lostText: false, others: null);

    testWidgets('takes a new link where only that helps', (tester) async {
      for (final (barred, wasIn, takes) in [
        (by(const BarredByService(EntryRefusalKnown.deviceRemoved)), true, true),
        (by(const BarredByService(EntryRefusalKnown.linkUsed)), false, true),
        (by(BarredHere.linkCut), false, true),
        (by(const BarredByService(EntryRefusalKnown.tooManyAttempts)), false, false),
        (by(const BarredByService(EntryRefusalKnown.tooManyDevices)), false, false),
        (null, true, false),
        (null, false, true),
      ]) {
        await tester.pumpWidget(const SizedBox());
        await door(tester, barred, wasIn: wasIn);
        expect(find.byType(LinkLetter), takes ? findsOneWidget : findsNothing, reason: '${barred?.why} $wasIn');
        expect(find.text('letter'), findsOneWidget);
      }
    });

    testWidgets('speaks of this device, and of no browser, when it kept nothing', (tester) async {
      await door(tester, by(BarredHere.notKept));
      expect(find.text(_n.notKeptSays), findsOneWidget);
      expect(find.text('letter'), findsNothing);
    });
  });
}

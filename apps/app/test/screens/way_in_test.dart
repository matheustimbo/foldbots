import 'dart:async';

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

  Future<WayIn> start(WidgetTester tester, MemoryPlace place, {TestDevice? device, double textScale = 1}) async {
    resize(tester, phone);
    tester.platformDispatcher.textScaleFactorTestValue = textScale;
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await tester.runAsync(() => everyPart.map((part) => part.fetch()).wait);
    final on = device ?? TestDevice();
    final way = WayIn(on, place, name: 'FoldBots no iPhone');
    addTearDown(way.dispose);
    await tester.pumpWidget(NativeApp(way: way, device: on, history: () => MemoryHistory('#/')));
    expect(find.text(t.app.connecting), findsOneWidget, reason: 'the first frame waits for nothing');
    expect(place.asked, isEmpty);
    await way.start();
    await tester.pumpAndSettle();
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

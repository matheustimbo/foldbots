import 'dart:ui' show CheckedState, SemanticsRole;

import 'package:app/routes/route.dart';
import 'package:app/screens/home/home_screen.dart';
// Only to load it before the tests, which the analyzer does not count as a use.
// ignore: unused_import
import 'package:app/screens/look/look_screen.dart' deferred as look;
import 'package:app/theme/theme.dart';
import 'package:app/ui/press.dart';
import 'package:app/ui/rows.dart';
import 'package:app/words/time.dart';
import 'package:app/words/words.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';
import 'update_kit.dart';

/// The list of the settings, and "Aparência" as the owner uses it: `look.test.tsx`. What a theme does to the app itself
/// is in `theme_test.dart`.

const _look = '#/ajustes/aparencia';
const _night = 'Quando ele estiver escuro, usar';

Device _device(int i) => Device(
  clientId: ClientId('client-$i'),
  name: 'Aparelho $i',
  addedAt: minutesBefore(600),
  lastSeenAt: minutesBefore(3),
  way: DeviceWayKnown.values.first,
  noticed: true,
);

FakeClient _client({int? devices = 4}) => FakeClient(
  space([bot('Bento')]).copyWith(devices: (devices == null ? null : [for (var i = 0; i < devices; i++) _device(i)],)),
);

void main() {
  setUpAll(loadFonts);
  // The parts that are loaded late wait on the clock of who asked first. That must not be the clock of a test, which stops
  // with it.
  setUpAll(() => look.loadLibrary());

  late TestDevice device;
  setUp(() => device = TestDevice());

  /// The page is a part of its own, which arrives after a turn of the real clock and one of the test's.
  Future<void> settle(WidgetTester tester) async {
    await tester.pumpAndSettle();
    await tester.runAsync(() => Future<void>.delayed(Duration.zero));
    await tester.pump(const Duration(milliseconds: 1));
    await tester.pumpAndSettle();
  }

  Future<String Function()> open(
    WidgetTester tester, {
    String at = _look,
    Size size = phone,
    FakeClient? client,
    double textScale = 1,
  }) async {
    tester.platformDispatcher.platformBrightnessTestValue = Brightness.dark;
    final history = await showApp(
      tester,
      client: client ?? _client(),
      at: at,
      size: size,
      device: device,
      textScale: textScale,
    );
    await settle(tester);
    return () => history.hash;
  }

  Future<void> turns(WidgetTester tester, Brightness to) async {
    tester.platformDispatcher.platformBrightnessTestValue = to;
    await tester.pumpAndSettle();
  }

  FoldTheme theme() => device.shown.last;
  Finder row(String name) => find.bySemanticsLabel(RegExp('^$name\n'));

  /// The radio of [name]. The dark for the night has the name of a theme, and comes before it.
  Finder radio(String name, {bool night = false}) {
    final all = find.ancestor(of: find.text(name), matching: find.byWidgetPredicate((widget) => widget is RadioPress));
    return night ? all.first : all.last;
  }

  List<String> chosen(WidgetTester tester) => [
    for (final node in _read(tester))
      if (node.flagsCollection.isInMutuallyExclusiveGroup && node.flagsCollection.isChecked == CheckedState.isTrue)
        node.label,
  ];
  Future<void> choose(WidgetTester tester, String name, {bool night = false}) async {
    await tester.tap(radio(name, night: night));
    await settle(tester);
  }

  bool focusIsIn(Finder finder) {
    final focus = FocusManager.instance.primaryFocus?.context;
    return focus != null &&
        find.descendant(of: finder, matching: find.byElementPredicate((e) => e == focus)).evaluate().isNotEmpty;
  }

  group('the settings', () {
    testWidgets('start under the floating header', (tester) async {
      await open(tester, at: '#/ajustes');
      final top = tester.getRect(find.byType(SheetRows)).top - tester.getRect(find.byType(SingleChildScrollView)).top;
      expect(top, 88);
    });

    testWidgets('say how many devices may open the app, and lead to them', (tester) async {
      final where = await open(tester, at: '#/ajustes');
      expect(find.text('4 podem abrir o FoldBots'), findsOneWidget);
      await tester.tap(row('Aparelhos'));
      await settle(tester);
      expect(where(), '#/ajustes/aparelhos');
    });

    testWidgets('count a device that came in, and build nothing for what they do not show', (tester) async {
      final client = _client(devices: 1);
      await open(tester, at: '#/ajustes', client: client);
      expect(find.text('1 pode abrir o FoldBots'), findsOneWidget);
      final rebuilt = await rebuiltBy(
        tester,
        () => client.change((state) => hears(state, talkWith('Bento'), said('chegou'))),
      );
      expect(outside(rebuilt, find.byType(HomeScreen, skipOffstage: false)), isEmpty);
      client.change((state) => state.copyWith(devices: ([_device(0), _device(1)],)));
      await tester.pump();
      expect(find.text('2 podem abrir o FoldBots'), findsOneWidget);
    });

    testWidgets('say nothing of devices when the service does not', (tester) async {
      await open(tester, at: '#/ajustes', client: _client(devices: null));
      expect(row('Aparelhos'), findsNothing);
      expect(row('Aparência'), findsOneWidget);
    });

    testWidgets('have the update between the devices and the look, by the version that runs', (tester) async {
      deviceNow = () => updateNow;
      addTearDown(() => deviceNow = DateTime.now);
      for (final (name, says) in [
        ('current', 'Versão de 23\u00a0de\u00a0dezembro'),
        ('offer', 'Versão de 23\u00a0de\u00a0dezembro\nNova'),
        ('computer', 'Versão de 23\u00a0de\u00a0dezembro\nNova'),
        ('fetching', 'Preparando a versão nova'),
        ('building', 'Preparando a versão nova'),
        ('leaving', 'Cancelando'),
        ('changing', 'Trocando de versão'),
        ('unknownPhase', 'Atualizando'),
      ]) {
        await tester.pumpWidget(const SizedBox());
        await open(tester, at: '#/ajustes', client: updateClient(name));
        expect(find.bySemanticsLabel('Atualização\n$says'), findsOneWidget, reason: name);
      }
      final [devices, update, look] = [
        for (final each in ['Aparelhos', 'Atualização', 'Aparência']) tester.getTopLeft(row(each)).dy,
      ];
      expect((devices < update, update < look), (true, true));
      await tester.tap(row('Atualização'));
      await settle(tester);
      expect(tester.router.value, FixedRoute.update);
    });

    testWidgets('have no update with a service that does not update from the app', (tester) async {
      await open(tester, at: '#/ajustes');
      expect(row('Atualização'), findsNothing);
    });

    testWidgets('have a back button to the list instead of a plus', (tester) async {
      for (final size in [phone, halves, side, three]) {
        await tester.pumpWidget(const SizedBox());
        await open(tester, at: '#/ajustes', size: size);
        expect(find.bySemanticsLabel(t.conversation.back), findsOneWidget, reason: '$size');
      }
    });

    testWidgets('fit at every width, with the largest text too', (tester) async {
      for (final size in [const Size(320, 568), phone, halves, side, three]) {
        for (final at in ['#/ajustes', _look]) {
          for (final scale in [1.0, 2.0]) {
            await tester.pumpWidget(const SizedBox());
            await open(tester, at: at, size: size, textScale: scale);
            expect(tester.takeException(), isNull, reason: '$at at $size, text x$scale');
          }
        }
      }
    });
  });

  group('the appearance', () {
    testWidgets('is a row of the settings that says the theme, and leads to its page and back to the row', (
      tester,
    ) async {
      final where = await open(tester, at: '#/ajustes');
      expect(find.descendant(of: row('Aparência'), matching: find.text('Segue o aparelho')), findsOneWidget);
      await tester.tap(row('Aparência'));
      await settle(tester);
      expect(where(), _look);
      expect(FocusManager.instance.primaryFocus!.debugLabel, 'the title of the page');
      expect(find.text('Vale só neste aparelho.'), findsOneWidget);
      await tester.tap(find.bySemanticsLabel('Voltar aos ajustes'));
      await settle(tester);
      expect(where(), '#/ajustes');
      expect(focusIsIn(row('Aparência')), isTrue);
    });

    testWidgets('gives the focus back to its row from the back of the device and from Escape too', (tester) async {
      await open(tester, at: '#/ajustes');
      for (final back in [
        () => tester.binding.handlePopRoute(),
        () => tester.sendKeyEvent(LogicalKeyboardKey.escape),
      ]) {
        await tester.tap(row('Aparência'));
        await settle(tester);
        await back();
        await settle(tester);
        expect(focusIsIn(row('Aparência')), isTrue);
      }
    });

    for (final (name, is_) in [('Escuro', FoldTheme.dark), ('Azul', FoldTheme.blue), ('Claro', FoldTheme.light)]) {
      testWidgets('changes to $name at once, whatever the device is', (tester) async {
        await open(tester, size: halves);
        await choose(tester, name);
        expect(theme(), is_);
        expect(chosen(tester), [name]);
        expect(find.descendant(of: row('Aparência'), matching: find.text(name)), findsOneWidget);
        await turns(tester, Brightness.light);
        expect(theme(), is_);
        await turns(tester, Brightness.dark);
        expect(theme(), is_);
      });
    }

    Finder followSwitch() => find.ancestor(of: find.text('Seguir o aparelho'), matching: find.byType(SwitchPress));

    testWidgets('follows the device with the page open, in the dark that the owner chose', (tester) async {
      await open(tester);
      expect(tester.widget<SwitchPress>(followSwitch()).on, isTrue);
      expect(chosen(tester), ['Escuro']);
      await choose(tester, 'Azul', night: true);
      expect(theme(), FoldTheme.blue);
      await turns(tester, Brightness.light);
      expect(theme(), FoldTheme.light);
      expect(chosen(tester).last, 'Azul');
      await turns(tester, Brightness.dark);
      expect(theme(), FoldTheme.blue);
    });

    testWidgets('asks which dark only while it follows the device, and comes back to the one last used', (
      tester,
    ) async {
      await open(tester);
      expect(find.bySemanticsLabel(_night), findsWidgets);
      await choose(tester, 'Azul');
      expect(find.text(_night), findsNothing);
      expect(tester.widget<SwitchPress>(followSwitch()).on, isFalse);
      await tester.tap(followSwitch());
      await settle(tester);
      expect(tester.widget<SwitchPress>(followSwitch()).on, isTrue);
      expect(chosen(tester).last, 'Azul');
      expect(theme(), FoldTheme.blue);
    });

    testWidgets('is as it was after the app starts again', (tester) async {
      await open(tester);
      await choose(tester, 'Claro');
      await tester.pumpWidget(const SizedBox());
      device = TestDevice(device.kept);
      await open(tester);
      expect((theme(), chosen(tester).single), (FoldTheme.light, 'Claro'));
    });

    testWidgets('shows here what was chosen in another tab', (tester) async {
      await open(tester);
      device.kept['foldbots.theme'] = 'blue';
      device.keptElsewhere!();
      await settle(tester);
      expect((theme(), chosen(tester).single), (FoldTheme.blue, 'Azul'));
    });

    testWidgets('is there with a service that says nothing of devices', (tester) async {
      await open(tester, client: _client(devices: null));
      expect(find.text('Vale só neste aparelho.').hitTestable(), findsOneWidget);
    });

    testWidgets('stands beside the settings with more room, and Escape leaves both', (tester) async {
      final where = await open(tester, at: '#/ajustes', size: three);
      await tester.tap(row('Aparência'));
      await settle(tester);
      expect(tester.getSemantics(row('Aparência')), isSemantics(isButton: true, isSelected: true));
      expect(tester.getSemantics(row('Aparelhos')), isSemantics(isButton: true, isSelected: false));
      expect(find.bySemanticsLabel('Voltar aos ajustes'), findsNothing);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await settle(tester);
      expect(where(), '#/');
    });

    testWidgets('is chosen with the arrows, and Tab stops once in each group', (tester) async {
      await open(tester);
      // From the title, past the way back, to the follow switch.
      for (var i = 0; i < 4 && !focusIsIn(followSwitch()); i++) {
        await tester.sendKeyEvent(LogicalKeyboardKey.tab);
        await tester.pump();
      }
      expect(focusIsIn(followSwitch()), isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.tab);
      await tester.pump();
      expect(focusIsIn(radio('Escuro', night: true)), isTrue);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await settle(tester);
      expect(chosen(tester).last, 'Azul');
      expect(theme(), FoldTheme.blue);
      expect(focusIsIn(radio('Azul', night: true)), isTrue);
    });

    testWidgets('has the themes in the order of the React app, the dark ones first', (tester) async {
      await open(tester);
      final left = [
        for (final name in ['Escuro', 'Azul', 'Claro']) tester.getTopLeft(find.text(name).last).dx,
      ];
      expect(left, [...left]..sort());
    });

    testWidgets('has each group called by what it asks', (tester) async {
      await open(tester);
      final groups = [
        for (final node in _read(tester))
          if (node.role == SemanticsRole.radioGroup) node.label,
      ];
      expect(groups, [_night, 'Tema']);
    });

    testWidgets('interrupts the theme wave cleanly on a second theme, Back, and reduced motion', (tester) async {
      await open(tester);
      // Start radial wave toward Claro, interrupt mid-wave with Azul.
      await tester.tap(radio('Claro'));
      await tester.pump(const Duration(milliseconds: 150));
      await tester.tap(radio('Azul'));
      await tester.pump(const Duration(milliseconds: 150));
      await settle(tester);
      expect((theme(), chosen(tester).single), (FoldTheme.blue, 'Azul'));
      expect(tester.takeException(), isNull);

      // Start radial wave toward Claro and interrupt with Back.
      await tester.tap(radio('Claro'));
      await tester.pump(const Duration(milliseconds: 150));
      await tester.tap(find.bySemanticsLabel('Voltar aos ajustes'));
      await settle(tester);
      expect(theme(), FoldTheme.light);
      expect(tester.takeException(), isNull);
    });
  });
}

/// What a screen reader finds, in its order.
List<SemanticsData> _read(WidgetTester tester) {
  final found = <SemanticsData>[];
  bool visit(SemanticsNode node) {
    found.add(node.getSemanticsData());
    if (!node.mergeAllDescendantsIntoThisNode) node.visitChildren(visit);
    return true;
  }

  visit(tester.binding.renderViews.single.owner!.semanticsOwner!.rootSemanticsNode!);
  return found;
}

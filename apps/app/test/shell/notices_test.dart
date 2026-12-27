import 'package:app/routes/route.dart';
import 'package:app/screens/home/home_screen.dart';
import 'package:app/shell/notices.dart';
import 'package:app/store/memory.dart';
import 'package:app/text/names.dart';
import 'package:app/ui/still.dart';
import 'package:app/words/time.dart';
import 'package:app/words/words.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// The strip of what another device did: `Notices.tsx`.
void main() {
  setUpAll(loadFonts);
  setUp(() => deviceNow = () => noon);
  tearDown(() => deviceNow = DateTime.now);

  late FakeClient client;
  Future<void> show(WidgetTester tester, ClientState state, {Size size = phone, double textScale = 1}) async {
    client = FakeClient(state.copyWith(clientId: (const ClientId('me'),)));
    await showApp(tester, client: client, size: size, textScale: textScale);
    await tester.pump(answerGuard);
  }

  Future<void> press(WidgetTester tester, String says) async {
    await tester.tap(find.text(says));
    await tester.pumpAndSettle();
  }

  final when = cameInAt(minutesBefore(10), noon);

  group('a device that came in', () {
    final state = space([bot('Bento')])
        .copyWith(devices: ([device('Telefone azul'), device('Tablet', by: 'Telefone azul')],));

    testWidgets('is told one at a time, with who let it in', (tester) async {
      await show(tester, state);
      expect(find.text(t.newcomer.says(isolate('Telefone azul'))), findsOneWidget);
      expect(find.text('${t.newcomer.oneOf(2)} $when'), findsOneWidget);
      await press(tester, t.newcomer.mine);
      expect(client.commandsOf<NoticeDevice>().single.clientId, const ClientId('device-Telefone azul'));
      expect(find.text(t.newcomer.says(isolate('Tablet'))), findsOneWidget);
      expect(find.text(t.newcomer.by(when, isolate('Telefone azul'))), findsOneWidget);
    });

    testWidgets('gives the focus to the title when the last one goes', (tester) async {
      await show(tester, state.copyWith(devices: ([device('Telefone azul')],)));
      await press(tester, t.newcomer.mine);
      expect(find.byType(HomeScreen), findsOneWidget);
      expect(find.text(t.newcomer.mine), findsNothing);
      expect(FocusManager.instance.primaryFocus!.debugLabel, 'the name of the space');
    });

    testWidgets('opens on the page of the devices when the owner does not know it', (tester) async {
      await show(tester, state, size: side);
      final context = tester.element(find.byType(NoticesStrip));
      await press(tester, t.newcomer.notMine);
      expect(OpenDevice.of(context).value, const ClientId('device-Telefone azul'));
      expect(client.commands, isEmpty);
    });

    testWidgets('is not told again for what does not change it', (tester) async {
      await show(tester, state);
      final rebuilt = await rebuiltBy(
        tester,
        () => client.change((state) => doing(state, 'Bento', BotActivityKnown.idle)),
      );
      final strip = find.byType(NoticesStrip);
      expect(rebuilt.where((each) => outside([each], strip).isEmpty), isEmpty);
    });
  });

  group('a bot in a folder of the owner', () {
    testWidgets('is told by its name and its folder, and dismissed by what was read', (tester) async {
      await show(tester, space([inFolder('Bento')]));
      expect(find.text(t.folderNotice.works(isolate('Bento'), isolate('fotos'))), findsOneWidget);
      await press(tester, t.newcomer.mine);
      expect(client.commandsOf<NoticeBots>().single.notices.single.noticeId, const FolderNoticeId('n1'));
    });

    testWidgets('is one of several of the same device', (tester) async {
      await show(tester, space([inFolder('Bento'), inFolder('Pipa', notice: leftIn('site', id: 'n2'))]));
      expect(find.text(t.folderNotice.several(2)), findsOneWidget);
      expect(find.textContaining(t.newBot.list([isolate('Bento'), isolate('Pipa')])), findsOneWidget);
    });

    testWidgets('leads to its own page when it was not the owner', (tester) async {
      await show(tester, space([inFolder('Bento')]));
      await press(tester, t.newcomer.notMine);
      expect(find.byType(HomeScreen), findsNothing);
      expect(client.commands, isEmpty);
    });

    testWidgets('reads what waits behind it only when the owner asks', (tester) async {
      await show(tester, space([inFolder('Bento', notice: leftIn('fotos', waiting: 2))]));
      final more = t.folderNotice.waiting(2);
      expect(find.text(more), findsOneWidget);
      expect(client.commandsOf<ReadFolderNotices>(), isEmpty);
      await press(tester, more);
      expect(client.commandsOf<ReadFolderNotices>().single.botId, botNamed('Bento'));
      expect(find.bySemanticsLabel(t.folderNotice.reading), findsOneWidget);
      final first = client.state.bots.single.folderNotice!;
      client.reply(
        client.idOf<ReadFolderNotices>(),
        FolderNoticesRead(
          botId: botNamed('Bento'),
          notices: [
            first,
            leftIn('site', id: 'n0'),
          ],
        ),
      );
      await tester.pumpAndSettle();
      expect(find.textContaining(isolate('site')), findsOneWidget);
    });
  });

  group('an update that another device began', () {
    UpdateNotice began(String id, {String by = 'Notebook', int minutes = 10}) => UpdateNotice(
      noticeId: UpdateNoticeId(id),
      clientId: ClientId('device-$by'),
      deviceName: by,
      at: minutesBefore(minutes),
      waiting: 0,
    );
    ClientState told(List<UpdateNotice> notices, {List<Device> devices = const []}) => space([bot('Bento')]).copyWith(
      devices: (devices,),
      update: HeldUpdate(now: anUpdate(notices: notices)),
    );

    testWidgets('is told by its name and the time, until the owner knows it', (tester) async {
      await show(tester, told([began('u1')]));
      expect(find.bySemanticsLabel(t.update.notice.label), findsOneWidget);
      expect(find.text(t.update.notice.began(isolate('Notebook'))), findsOneWidget);
      expect(find.text('${t.time.today}, ${clockTime(minutesBefore(10))}'), findsOneWidget);
      await press(tester, t.update.notice.mine);
      expect(client.commandsOf<DismissUpdateNotice>().single.noticeId, const UpdateNoticeId('u1'));
      expect(find.text(t.update.notice.mine), findsNothing);
      expect(FocusManager.instance.primaryFocus!.debugLabel, 'the name of the space');
    });

    testWidgets('of a device with no name, on another day', (tester) async {
      await show(tester, told([began('u1', by: ' ', minutes: 3 * 24 * 60)]));
      expect(find.text(t.update.notice.began(isolate(t.devices.unnamed))), findsOneWidget);
      expect(find.text(addedAt(minutesBefore(3 * 24 * 60), noon)), findsOneWidget);
    });

    testWidgets('counts the ones that wait behind it', (tester) async {
      await show(tester, told([began('u1', minutes: 20), began('u2')], devices: [device('Tablet')]));
      expect(find.textContaining(t.newcomer.oneOf(3)), findsOneWidget);
    });

    testWidgets('gives way to the next one of the same device', (tester) async {
      await show(tester, told([began('u1', minutes: 20)]));
      client.change(
        (state) => state.copyWith(
          update: HeldUpdate(now: anUpdate(notices: [began('u2')])),
        ),
      );
      await tester.pumpAndSettle();
      await tester.pump(answerGuard);
      expect(find.text('${t.time.today}, ${clockTime(minutesBefore(10))}'), findsOneWidget);
      await press(tester, t.update.notice.mine);
      expect(client.commandsOf<DismissUpdateNotice>().single.noticeId, const UpdateNoticeId('u2'));
    });

    testWidgets('opens on the page of the devices when the owner does not know it', (tester) async {
      await show(tester, told([began('u1')], devices: [device('Notebook', noticed: true)]), size: side);
      final context = tester.element(find.byType(NoticesStrip));
      await press(tester, t.newcomer.notMine);
      expect(OpenDevice.of(context).value, const ClientId('device-Notebook'));
      expect(client.commands, isEmpty);
    });
  });

  group('how the update of this device ended', () {
    ClientState ended(UpdateResult result, {UpdateOffer? offer}) => space([bot('Bento')]).copyWith(
      update: HeldUpdate(
        now: anUpdate(
          offer: offer,
          last: EndedUpdate(
            run: UpdateRun(
              runId: const UpdateRunId('run-1'),
              by: const UpdateDevice(clientId: ClientId('me'), deviceName: 'Este'),
              at: minutesBefore(20),
            ),
            offerId: const UpdateOfferId('offer-1'),
            result: result,
            at: minutesBefore(10),
          ),
        ),
      ),
    );

    testWidgets('is told when it failed, and is not for the strip to dismiss', (tester) async {
      await show(tester, ended(UpdateResultKnown.failed));
      expect(find.text(t.update.notice.failed.says), findsOneWidget);
      expect(find.text(t.update.notice.failed.hint), findsOneWidget);
      for (final none in [t.update.notice.mine, t.newcomer.mine, t.newcomer.notMine]) {
        expect(find.text(none), findsNothing);
      }
    });

    testWidgets('is told when it went back, with the version that runs', (tester) async {
      await show(tester, ended(UpdateResultKnown.wentBack));
      expect(find.text(t.update.notice.wentBack.says), findsOneWidget);
      final made = DateTime.parse(sampleAt.value).toLocal();
      final said = tester
          .widgetList<Text>(find.descendant(of: find.byType(NoticesStrip), matching: find.byType(Text)))
          .map((text) => text.data!)
          .singleWhere((text) => text.startsWith('O FoldBots'));
      expect(said, matches(RegExp('^O FoldBots voltou para a de ${made.day}\u00A0de\u00A0[a-zç]+')));
      expect(said, isNot(contains(':')));
    });

    testWidgets('leaves once the owner read why, and holds back no other notice', (tester) async {
      final state = ended(UpdateResultKnown.failed);
      await show(tester, state.copyWith(bots: [inFolder('Bento')], devices: (const [],)));
      final behind = find.text(t.folderNotice.works(isolate('Bento'), isolate('fotos')));
      expect(behind, findsNothing, reason: 'one is told at a time');
      expect(find.textContaining(t.newcomer.oneOf(2)), findsOneWidget);
      await press(tester, t.update.notice.why);
      expect(tester.router.value, FixedRoute.update);
      expect(find.text(t.update.failed.says), findsOneWidget);
      await tester.tap(find.bySemanticsLabel(t.devices.back));
      await tester.pumpAndSettle();
      tester.router.up();
      await tester.pumpAndSettle();
      expect(find.text(t.update.notice.failed.says), findsNothing);
      expect(behind, findsOneWidget);
    });

    testWidgets('has its answer under its words on a phone, and not beside them', (tester) async {
      await show(tester, ended(UpdateResultKnown.failed));
      final says = tester.getRect(find.text(t.update.notice.failed.hint));
      expect(tester.getRect(find.text(t.update.notice.why)).top, greaterThan(says.bottom));
    });

    testWidgets('with the hour too when the newer version is of the same day', (tester) async {
      await show(tester, ended(UpdateResultKnown.wentBack, offer: anOffer()));
      expect(find.textContaining(',\u00A0${clockTime(sampleAt)}'), findsOneWidget);
    });
  });

  testWidgets('nothing is cut at 200% text, at any width', (tester) async {
    final state = space([inFolder('Bento com um nome bem comprido', notice: leftIn('fotos-da-familia', waiting: 2))])
        .copyWith(devices: ([device('Telefone azul da sala de estar')],));
    final update = HeldUpdate(
      now: anUpdate(
        notices: [
          UpdateNotice(
            noticeId: const UpdateNoticeId('u1'),
            clientId: const ClientId('device-Notebook'),
            deviceName: 'Notebook da sala de estar',
            at: minutesBefore(10),
            waiting: 0,
          ),
        ],
      ),
    );
    for (final size in [phone, halves, side, three]) {
      for (final each in [
        state,
        space([bot('Bento')]).copyWith(update: update),
      ]) {
        await show(tester, each, size: size, textScale: 2);
        expect(tester.takeException(), isNull, reason: '$size');
      }
    }
  });

  group('a routine that another device wrote', () {
    const weekdays = WeeklySchedule(
      days: [
        WeekdayKnown.monday,
        WeekdayKnown.tuesday,
        WeekdayKnown.wednesday,
        WeekdayKnown.thursday,
        WeekdayKnown.friday,
      ],
      hour: 8,
      minute: 0,
      zone: ZoneName('America/Sao_Paulo'),
    );
    ClientState written(RoutineWriting what, {RoutineSchedule schedule = weekdays}) => space([bot('Nilo')]).copyWith(
      routines: readRoutines([
        aRoutine(
          'r1',
          bot: 'bot-Nilo',
          channel: 'talk-Nilo',
          name: 'Resumo da manhã',
          schedule: schedule,
          notices: [
            RoutineNotice(
              noticeId: const RoutineNoticeId('n1'),
              clientId: const ClientId('device-Notebook'),
              deviceName: 'Notebook',
              what: what,
              at: minutesBefore(10),
            ),
          ],
        ),
      ]),
    );

    testWidgets('is told, with when it runs, and goes away when the owner knows it', (tester) async {
      await show(tester, written(RoutineWritingKnown.created));
      expect(find.text('Rotina nova: ${isolate('Resumo da manhã')}'), findsOneWidget);
      expect(
        find.text(
          'Criada no aparelho ${isolate('Notebook')}, ${onDayAt(minutesBefore(10), noon)}. '
          '${isolate('Nilo')} roda de segunda a sexta às 8h. '
          'Se não foi você, remova a rotina e tire o aparelho.',
        ),
        findsOneWidget,
      );
      await press(tester, 'Dispensar');
      expect(client.commandsOf<DismissRoutineNotice>().single.noticeId, const RoutineNoticeId('n1'));
      expect(find.text('Dispensar'), findsNothing);
    });

    testWidgets('leads to the routine', (tester) async {
      await show(tester, written(RoutineWritingKnown.created));
      await press(tester, 'Ver a rotina');
      expect(tester.router.value, const RoutineRoute(RoutineId('r1')));
    });

    testWidgets('that was changed is not called new, and unknown times are not told', (tester) async {
      await show(
        tester,
        written(RoutineWritingKnown.changed, schedule: const RoutineScheduleUnknown({'kind': 'moon'})),
      );
      expect(find.text('Rotina mudada: ${isolate('Resumo da manhã')}'), findsOneWidget);
      expect(find.textContaining('roda'), findsNothing);
    });
  });
}

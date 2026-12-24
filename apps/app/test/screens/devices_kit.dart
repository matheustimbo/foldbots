import 'package:app/ui/asking.dart';
import 'package:app/ui/still.dart';
import 'package:app/words/time.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../app_kit.dart';

/// The owner's devices in the design's own example, as `apps/web/mock/devices.ts` has them, and a service that answers
/// what the pages ask.

/// 26 December 2026, 14:30, where the device is.
final now = DateTime(2026, 12, 26, 14, 30);

typedef When = (int daysAgo, int hour, int minute);
typedef _Example = ({String name, String? by, When added, When? seen, bool fresh});

_Example _one(String name, When added, {String? by, When? seen, bool fresh = false}) =>
    (name: name, by: by, added: added, seen: seen, fresh: fresh);

final _examples = <String, _Example>{
  'pc': _one('Computador', (35, 18, 20)),
  'note': _one('Notebook', (33, 14, 10), by: 'pc'),
  'cel': _one('Celular', (33, 14, 32), by: 'note'),
  'old': _one('Celular antigo', (29, 8, 15), by: 'cel', seen: (18, 12, 0)),
  'kitchen': _one('Tablet da cozinha', (18, 19, 40), by: 'pc', seen: (1, 20, 0)),
  'tv': _one('TV da sala', (16, 21, 5), by: 'pc', seen: (2, 21, 0)),
  'office': _one('Computador do escritório', (14, 9, 12), seen: (0, 9, 0)),
  'officeNote': _one('Notebook do escritório', (14, 9, 30), by: 'office', seen: (0, 8, 0)),
  'officeCel': _one('Celular do escritório', (13, 11, 2), by: 'officeNote', seen: (1, 18, 0)),
  'show': _one('Tablet da mostra', (7, 16, 44), by: 'officeCel', seen: (3, 17, 0)),
  'spare': _one('Celular reserva da equipe de montagem', (6, 10, 18), by: 'officeCel', seen: (3, 17, 0)),
  'monitor': _one('Monitor da recepção', (4, 13, 27), by: 'officeNote', seen: (0, 9, 0)),
  'new': _one('Celular novo', (0, 10, 26), by: 'pc', fresh: true),
  'blue': _one('Telefone azul', (0, 14, 12), by: 'note'),
  'lent': _one('Tablet emprestado', (0, 10, 41), by: 'note', fresh: true),
  'bedroom': _one('TV do quarto', (0, 11, 3), by: 'pc', fresh: true),
};

const _four = ['pc', 'note', 'cel', 'kitchen'];
const _sets = {
  'one': ['pc'],
  'four': _four,
  'twelve': [
    ...['pc', 'note', 'cel', 'old', 'kitchen', 'tv', 'office'],
    ...['officeNote', 'officeCel', 'show', 'spare', 'monitor'],
  ],
  // Five in a row, each let in by the one before.
  'deep': ['pc', 'note', 'cel', 'office', 'officeNote', 'officeCel', 'show', 'spare'],
  'new': [..._four, 'new'],
  'blue': [..._four, 'blue'],
};

ClientId deviceId(String key) => ClientId('client-$key');

Timestamp _at(When when) => Timestamp(
  DateTime(now.year, now.month, now.day - when.$1, when.$2, when.$3).toUtc().toIso8601String().replaceFirst('.000', ''),
);

List<Device> devicesOf(String set) => [
  for (final key in _sets[set]!)
    if (_examples[key]! case (:final name, :final by, :final added, :final seen, :final fresh))
      aDevice(
        key,
        name: name,
        added: added,
        seen: seen,
        by: set == 'deep' && key == 'spare' ? 'show' : by,
        noticed: !fresh,
      ),
];

Device aDevice(
  String key, {
  required String name,
  When added = (3, 10, 0),
  When? seen,
  String? by,
  bool noticed = true,
}) => Device(
  clientId: deviceId(key),
  name: name,
  addedAt: _at(added),
  lastSeenAt: _at(seen ?? (0, now.hour, now.minute)),
  way: DeviceWayKnown.network,
  noticed: noticed,
  addedBy: by == null ? null : deviceId(by),
  authorRemoved: false,
);

/// As many as a space takes, each fourth one starting a branch of its own.
List<Device> manyDevices([int count = 32]) => [
  for (var i = 0; i < count; i++)
    aDevice(
      '$i',
      name: 'Aparelho ${i + 1}',
      added: (40 - i, 10, 0),
      seen: i == 0 ? null : (i % 9, 9, 0),
      by: i % 4 == 0 ? null : '${i - 1}',
    ),
];

/// A space with [devices], of which this one is [me].
ClientState withDevices(List<Device> devices, {String me = 'cel'}) =>
    space([bot('Bento'), bot('Pipa')]).copyWith(devices: (devices,), clientId: (deviceId(me),));

/// The service: what it does with a command, and what it tells then.
extension Service on FakeClient {
  List<Device> get devices => state.devices!;

  void tells(List<Device> devices) => event(DevicesChanged(devices: devices));

  /// A device leaves, whoever removed it. Those it let in pass to its author. [told]: a service of version 5 or newer
  /// says that their own left.
  void leaves(ClientId id, {bool told = true}) {
    final gone = devices.firstWhere((d) => d.clientId == id);
    tells([
      for (final d in devices)
        if (d.clientId != id)
          d.addedBy == id ? _changed(d, addedBy: gone.addedBy, authorRemoved: (told ? true : null,)) : d,
    ]);
  }

  /// It does the removal that was asked last.
  void removes({bool told = true}) {
    final commandId = idOf<RemoveDevice>();
    final id = commandsOf<RemoveDevice>().last.clientId;
    leaves(id, told: told);
    reply(commandId, DevicesRemoved(clientIds: [id]));
  }

  void renames(ClientId id, String name) =>
      tells([for (final d in devices) d.clientId == id ? _changed(d, name: name, addedBy: d.addedBy) : d]);

  void notices(ClientId id) =>
      tells([for (final d in devices) d.clientId == id ? _changed(d, noticed: true, addedBy: d.addedBy) : d]);

  void seesAgain(ClientId id) => tells([
    for (final d in devices)
      d.clientId == id ? _changed(d, addedBy: d.addedBy, lastSeenAt: _at((0, now.hour, now.minute))) : d,
  ]);

  /// It makes the link that was asked last, which lasts five minutes.
  void makesLink({String id = 'link-1', String? address = 'https://machine.example-tailnet.ts.net'}) => reply(
    idOf<CommandMakeDeviceLink>(),
    DeviceLinkMade(
      linkId: DeviceLinkId(id),
      code: DeviceLinkCode(codeOf(id)),
      endsAt: sampleTime(clock() ~/ 1000 + 300),
      address: address,
    ),
  );

  void endsLink(DeviceLinkEnding ending, {String id = 'link-1'}) =>
      event(DeviceLinkEnded(linkId: DeviceLinkId(id), ending: ending));

  /// A device comes in by the open link.
  void letsIn(String key, {required String name}) {
    tells([...devices, aDevice(key, name: name, added: (0, now.hour, now.minute), by: 'cel', noticed: false)]);
    endsLink(UsedLink(clientId: deviceId(key)));
  }

  void goesOffline() => change((state) => state.copyWith(status: ConnectionStatus.offline));
}

/// The made-up code of a link: whoever had a real one would get in.
String codeOf(String linkId) => linkId.padRight(22, 'x');

Device _changed(
  Device d, {
  required ClientId? addedBy,
  String? name,
  bool? noticed,
  Timestamp? lastSeenAt,
  (bool?,)? authorRemoved,
}) => Device(
  clientId: d.clientId,
  name: name ?? d.name,
  addedAt: d.addedAt,
  lastSeenAt: lastSeenAt ?? d.lastSeenAt,
  way: d.way,
  noticed: noticed ?? d.noticed,
  addedBy: addedBy,
  authorRemoved: authorRemoved == null ? d.authorRemoved : authorRemoved.$1,
);

/// The clock of the tests is [now].
void standStill() {
  setUp(() => deviceNow = () => now);
  tearDown(() => deviceNow = DateTime.now);
}

/// The text without the marks that keep each name's direction to itself.
String plain(String text) => text.replaceAll(RegExp('[\u2068\u2069]'), '').replaceAll('\u00a0', ' ');

/// Text on screen as the owner reads it.
Finder says(Pattern text) => find.byWidgetPredicate((widget) {
  if (widget is! Text) return false;
  final all = plain(widget.data ?? widget.textSpan!.toPlainText());
  return text is String ? all == text : text.matchAsPrefix(all) != null;
}, description: 'text "$text"');

/// All the texts in [finder], in the order they are drawn.
List<String> textsIn(Finder finder) => [
  for (final element in find.descendant(of: finder, matching: find.byType(Text), matchRoot: true).evaluate())
    if (element.widget case final Text text) plain(text.data ?? text.textSpan!.toPlainText()),
];

/// Until a second press counts: one frame has the question, and the next begins once it is on screen.
Future<void> askedLongEnough(WidgetTester tester) => _still(tester, Asking.armed);

/// Until a press on what has just come counts.
Future<void> seenLongEnough(WidgetTester tester) => _still(tester, answerGuard);

Future<void> _still(WidgetTester tester, Duration time) async {
  await tester.pump();
  await tester.pump();
  await tester.pump(time);
}

/// A press with a finger, or as [kind], and what comes of it.
Future<void> press(WidgetTester tester, Finder finder, {PointerDeviceKind kind = PointerDeviceKind.touch}) async {
  await tester.tap(finder, kind: kind);
  await tester.pump();
  await tester.pump();
}

/// A page that opens slides in, and its part of the build comes first.
Future<void> arrived(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 400));
  await tester.pump();
}

/// What the page said in passing goes, and no timer is left.
Future<void> hushed(WidgetTester tester) => tester.pump(const Duration(seconds: 4));

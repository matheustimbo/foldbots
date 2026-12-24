import 'package:flutter/foundation.dart';
import 'package:foldbots_client/foldbots_client.dart';

import '../../text/names.dart';
import '../../ui/icon.dart';
import '../../words/sentences.dart';
import '../../words/time.dart';
import '../../words/words.dart';

/// What the page says of each device, in words where the time does not change them. Two are equal when the page says the
/// same, so a list that the service tells again rebuilds only the rows that changed.
typedef DeviceFactsOf = ({
  ClientId clientId,
  String name,
  Timestamp addedAt,
  Timestamp lastSeenAt,

  /// Who let it in. Null: nothing says who, or [authorRemoved] says that they left.
  String? author,
  bool authorRemoved,

  /// The names of those it let in, or null when there is none.
  String? letIn,

  /// What its removal does.
  String effect,
  bool isThis,
});

/// The devices of [state] by their id. It keeps its last answer while nothing it reads changed.
Map<ClientId, DeviceFactsOf> factsOf(ClientState state) {
  final from = (state.devices, state.removed, state.clientId);
  if (_isSame(from, _factsFrom)) return _facts;
  _factsFrom = from;
  return _facts = _allFacts(state.devices ?? const [], state.removed, state.clientId);
}

typedef _Read = (List<Device>?, List<RemovedDevice>, ClientId?);
bool _isSame(_Read a, _Read? b) => b != null && identical(a.$1, b.$1) && identical(a.$2, b.$2) && a.$3 == b.$3;
_Read? _factsFrom;
Map<ClientId, DeviceFactsOf> _facts = const {};

Map<ClientId, DeviceFactsOf> _allFacts(List<Device> devices, List<RemovedDevice> removed, ClientId? me) => {
  for (final device in devices)
    device.clientId: () {
      final author = authorOf(device, devices, removed);
      final letIn = letInBy(devices, device.clientId, removed);
      return (
        clientId: device.clientId,
        name: device.name,
        addedAt: device.addedAt,
        lastSeenAt: device.lastSeenAt,
        author: author is KnownAuthor ? author.device.name : null,
        authorRemoved: author is RemovedAuthor,
        letIn: letIn.isEmpty ? null : letIn.map((d) => isolate(d.name)).join(', '),
        effect: _effectOf(device, letIn, me, isLast: devices.length < 2),
        isThis: device.clientId == me,
      );
    }(),
};

/// What one removal does, said before the first press.
String _effectOf(Device device, List<Device> letIn, ClientId? me, {required bool isLast}) {
  final words = t.devices.effect;
  if (device.clientId == me) return isLast ? words.lastOne : words.thisOne;
  final others = [
    for (final d in letIn)
      if (d.clientId != me) d,
  ];
  final isThisOneToo = others.length < letIn.length;
  return [
    words.other,
    if (others.isNotEmpty) words.leaves(others.length, isolate(others.first.name)),
    if (isThisOneToo) others.isEmpty ? words.onlyThisOne : words.andThisOne,
  ].join(' ');
}

/// Stand-in for the client's own `letInBy`, which `foldbots_client.dart` hides: those that came in by [clientId], and not
/// those that only stand under it since their own author left.
List<Device> letInBy(List<Device> devices, ClientId clientId, List<RemovedDevice> removed) => [
  for (final d in devices)
    if (d.addedBy == clientId && authorOf(d, devices, removed) is! RemovedAuthor) d,
];

/// Whether a device came in that the owner did not say they know.
bool isFresh(ClientState state, ClientId clientId) {
  if (!identical(state.devices, _freshFrom.$1) ||
      !identical(state.pending, _freshFrom.$2) ||
      state.clientId != _freshFrom.$3) {
    _freshFrom = (state.devices, state.pending, state.clientId);
    _fresh = {for (final d in newcomers(state)) d.clientId};
  }
  return _fresh.contains(clientId);
}

(Object?, Object?, ClientId?) _freshFrom = (null, null, null);
Set<ClientId> _fresh = const {};

enum DeviceOrder { use, author }

/// Deeper than this a row stops moving right, and says in words who let its device in.
const deepest = 3;

/// Where a device stands in the list.
@immutable
final class RowPlace {
  const RowPlace(this.clientId, {this.level = 0, this.drawn = false, this.more = const [], this.branches = false});

  final ClientId clientId;

  /// How far right it is.
  final int level;

  /// A line goes to it from the one that let it in.
  final bool drawn;

  /// At each level before its own, whether a line goes on down past it.
  final List<bool> more;

  /// A line goes down from it, to one it let in.
  final bool branches;

  @override
  bool operator ==(Object other) =>
      other is RowPlace &&
      other.clientId == clientId &&
      other.level == level &&
      other.drawn == drawn &&
      other.branches == branches &&
      listEquals(other.more, more);
  @override
  int get hashCode => Object.hash(clientId, level, drawn, branches, more.length);
}

/// One that the owner has left to look at, with the name of the device that let it in.
typedef LeftBehind = ({ClientId clientId, String by});

/// What the page is made of: which rows, in which order, and who is left to look at after a removal.
@immutable
final class DevicesLayout {
  const DevicesLayout({required this.count, required this.rows, required this.gone, required this.left});
  final int count;
  final List<RowPlace> rows;

  /// The names of those that left. Empty: there is nobody to look at.
  final List<String> gone;
  final List<LeftBehind> left;

  bool get hasCard => left.isNotEmpty;

  @override
  bool operator ==(Object other) =>
      other is DevicesLayout &&
      other.count == count &&
      listEquals(other.rows, rows) &&
      listEquals(other.gone, gone) &&
      listEquals(other.left, left);
  @override
  int get hashCode => Object.hash(count, rows.length, gone.length, left.length);
}

/// The layout of the page, or null when the service tells of no devices. It keeps its last answer as [factsOf] does.
DevicesLayout? layoutOf(ClientState state, DeviceOrder order) {
  final devices = state.devices;
  if (devices == null) return null;
  final from = (devices, state.removed, state.clientId);
  final last = _layout;
  if (last != null && _layoutOrder == order && _isSame(from, _layoutFrom)) return last;
  _layoutFrom = from;
  _layoutOrder = order;
  return _layout = _layoutNow(devices, state.removed, state.clientId, order);
}

_Read? _layoutFrom;
DeviceOrder? _layoutOrder;
DevicesLayout? _layout;

DevicesLayout _layoutNow(List<Device> devices, List<RemovedDevice> removed, ClientId? me, DeviceOrder order) {
  final after = aftermath(devices, removed, me);
  final inCard = {for (final each in after?.left ?? const <({Device device, String by})>[]) each.device.clientId};
  final rest = [
    for (final d in devices)
      if (!inCard.contains(d.clientId)) d,
  ];
  return DevicesLayout(
    count: devices.length,
    rows: switch (order) {
      DeviceOrder.use => [for (final d in byLastUse(rest, me)) RowPlace(d.clientId)],
      DeviceOrder.author => _tree(byAuthor(rest, removed, devices)),
    },
    gone: after?.gone ?? const [],
    left: [
      for (final (:device, :by) in after?.left ?? const <({Device device, String by})>[])
        (clientId: device.clientId, by: by),
    ],
  );
}

List<RowPlace> _tree(List<Placed> placed) => [
  for (final (i, (:device, :depth, :more)) in placed.indexed)
    () {
      final level = depth < deepest ? depth : deepest;
      return RowPlace(
        device.clientId,
        level: level,
        drawn: depth > 0 && depth <= deepest,
        more: more.take(level).toList(),
        branches: depth < deepest && i + 1 < placed.length && placed[i + 1].depth > depth,
      );
    }(),
];

// Words

Pic picOf(String name) => switch (deviceKind(name)) {
  DeviceKind.phone => Pic.phone,
  DeviceKind.tablet => Pic.tablet,
  DeviceKind.notebook => Pic.notebook,
  DeviceKind.computer => Pic.computer,
  DeviceKind.tv => Pic.tv,
  null => Pic.device,
};

String seenAs(Timestamp lastSeenAt, DateTime now) => switch (lastSeen(lastSeenAt, now)) {
  null => t.devices.inUse,
  final day => t.devices.seen(day),
};

/// When a device came in, and by whom. [drawn]: a line says by whom.
String cameInText(DeviceFactsOf device, DateTime now, {required bool drawn}) {
  final DeviceFactsOf(:addedAt, :author, :authorRemoved) = device;
  if (authorRemoved) return t.devices.byRemoved(dayAdded(addedAt, now));
  return author == null || drawn
      ? t.devices.cameIn(cameIn(addedAt, now))
      : t.devices.by(isolate(author), dayAdded(addedAt, now));
}

/// Stand-in for a shared one, as `whyNot` of the React app's `words.ts`: why something came to nothing.
String whyNot(Reason reason) => switch (reason) {
  Rejected(:final rejection) => refusalText(rejection),
  Unheard.undecodable => t.refusalUndecodable,
  Unheard.unknownReply => t.refusalUnknownReply,
  Unheard.noAnswer || Unheard.neverKnown => t.devices.noAnswer,
};

// The owner's devices: how the screens order them, and what the app notes of one before it leaves. Pure.
import 'dart:convert';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'bots.dart';
import 'collections.dart';
import 'read.dart';
import 'state.dart';

// The kind

enum DeviceKind { phone, tablet, notebook, computer, tv }

final _kinds = {
  DeviceKind.phone: RegExp(
    r'\b(?:celular|cel|telefone|smartphone|phone|iphone|android)\b',
  ),
  DeviceKind.tablet: RegExp(r'\b(?:tablet|ipad|tab)\b'),
  DeviceKind.notebook: RegExp(r'\b(?:notebook|laptop|macbook|chromebook)\b'),
  DeviceKind.computer: RegExp(
    r'\b(?:computador|pc|desktop|monitor|imac|mac|windows|linux)\b',
  ),
  DeviceKind.tv: RegExp(r'\b(?:tv|televisao|televisor)\b'),
};

/// The contract does not say what a device is, so its name does: the first word that says it. Null
/// when none does.
DeviceKind? deviceKind(String name) {
  final plain = plainName(name);
  DeviceKind? found;
  var first = plain.length;
  for (final MapEntry(key: kind, value: said) in _kinds.entries) {
    final at = plain.indexOf(said);
    if (at >= 0 && at < first) (found, first) = (kind, at);
  }
  return found;
}

// The orders

/// This device first, and then the one seen last.
List<Device> byLastUse(List<Device> devices, ClientId? me) =>
    sortedBy(devices, (a, b) {
      if (a.clientId == me) return b.clientId == me ? 0 : -1;
      if (b.clientId == me) return 1;
      return milliseconds(b.lastSeenAt).compareTo(milliseconds(a.lastSeenAt));
    });

/// A device among those that let each other in. `depth`: how many stand above it, up to the first of
/// its branch. `more`: at each level above it, from the first, whether another device comes further
/// down on the same line.
typedef Placed = ({Device device, int depth, List<bool> more});

/// Each device under the one that let it in, the one added first first. One whose author is not
/// among them, or was removed ([authorOf]), starts a branch. [all]: the whole list, when [devices]
/// is a part of it. Devices under each other, which no service sends, are all here, and each once.
List<Placed> byAuthor(
  List<Device> devices,
  List<RemovedDevice> removed, [
  List<Device>? all,
]) {
  final sorted = sortedBy(
    devices,
    (a, b) => milliseconds(a.addedAt).compareTo(milliseconds(b.addedAt)),
  );
  final authors = {
    for (final d in devices) d.clientId: authorOf(d, all ?? devices, removed),
  };
  bool isUnder(Device device, ClientId above) =>
      switch (authors[device.clientId]) {
        KnownAuthor(device: final author) => author.clientId == above,
        _ => false,
      };
  final placed = <ClientId>{};
  final rows = <Placed>[];
  void place(Device device, int depth, List<bool> more) {
    placed.add(device.clientId);
    rows.add((device: device, depth: depth, more: more));
    final under = [
      for (final d in sorted)
        if (isUnder(d, device.clientId) && !placed.contains(d.clientId)) d,
    ];
    for (final (i, d) in under.indexed) {
      if (placed.contains(d.clientId)) continue;
      place(d, depth + 1, [...more, i < under.length - 1]);
    }
  }

  for (final device in sorted) {
    if (!devices.any((d) => isUnder(device, d.clientId))) {
      place(device, 0, const []);
    }
  }
  for (final device in sorted) {
    if (!placed.contains(device.clientId)) place(device, 0, const []);
  }
  return rows;
}

/// Who let a device in, as far as this app can say.
sealed class DeviceAuthor {
  const DeviceAuthor();
}

final class KnownAuthor extends DeviceAuthor {
  const KnownAuthor(this.device);
  final Device device;
}

final class RemovedAuthor extends DeviceAuthor {
  const RemovedAuthor();
}

/// Who let [device] in. The one place that says it, for every screen. `addedBy` says where a device
/// stands, and not who let it in: once its author left it stands under the author's own. That it
/// moved up is what the service says in `authorRemoved`. Of a device it does not say that of, as one
/// older than version 5 never does, it is known from what this device noted as it removed the
/// author. Null: nothing says who it was.
DeviceAuthor? authorOf(
  Device device,
  List<Device> devices,
  List<RemovedDevice> removed,
) {
  bool isIn(ClientId id) => devices.any((d) => d.clientId == id);
  final isRemoved =
      device.authorRemoved ??
      removed.any(
        (r) => r.letIn.contains(device.clientId) && !isIn(r.clientId),
      );
  if (isRemoved) return const RemovedAuthor();
  final author = devices.find((d) => d.clientId == device.addedBy);
  return author == null ? null : KnownAuthor(author);
}

/// The devices that came in by [clientId], and not those that only stand under it since their own
/// author left.
List<Device> letInBy(
  List<Device> devices,
  ClientId clientId,
  List<RemovedDevice> removed,
) => [
  for (final d in devices)
    if (d.addedBy == clientId &&
        authorOf(d, devices, removed) is! RemovedAuthor)
      d,
];

// A removal

/// The notes as text that this device keeps, in the shape the React app writes.
String writeRemoved(List<RemovedDevice> notes) => jsonEncode([
  for (final note in notes)
    {
      'clientId': note.clientId.value,
      'name': note.name,
      'letIn': [for (final id in note.letIn) id.value],
      'looked': note.looked,
    },
]);

/// The notes that were kept. What is not one, as an app of another version may have left, is none.
List<RemovedDevice> readRemoved(String? kept) {
  if (kept == null) return const [];
  final Object? notes;
  try {
    notes = jsonDecode(kept);
  } on FormatException {
    return const [];
  }
  if (notes is! List<Object?>) return const [];
  return [
    for (final note in notes)
      if (note
          case {
            'clientId': final String clientId,
            'name': final String name,
            'letIn': final List<Object?> letIn,
            'looked': final bool looked,
          }
          when letIn.every((id) => id is String))
        RemovedDevice(
          clientId: ClientId(clientId),
          name: name,
          letIn: [for (final id in letIn.cast<String>()) ClientId(id)],
          looked: looked,
        ),
  ];
}

/// What the owner has left to look at after a removal. `gone`: the names of those that left, in
/// order. `left`: who came in by them and is still in, with the name of the one that let each in.
typedef Aftermath = ({
  List<String> gone,
  List<({Device device, String by})> left,
});

/// Null when nobody but [me] is left to look at. A device that is still in has not left, whatever
/// was noted of it.
Aftermath? aftermath(
  List<Device> devices,
  List<RemovedDevice> removed,
  ClientId? me,
) {
  final gone = [
    for (final r in removed)
      if (!r.looked && !devices.any((d) => d.clientId == r.clientId)) r,
  ];
  final left = [
    for (final RemovedDevice(:name, :letIn) in gone)
      for (final id in letIn)
        if (devices.find((d) => d.clientId == id && id != me)
            case final device?)
          (device: device, by: name),
  ];
  return left.isEmpty
      ? null
      : (gone: [for (final r in gone) r.name], left: left);
}

/// The notes once [devices] is the list: of those still in as they were, and of those that left
/// while the owner has some of who they let in to look at, or while one of these is in and the
/// service does not say that its author left.
List<RemovedDevice> keptNotes(
  List<Device> devices,
  List<RemovedDevice> removed,
  ClientId? me,
) {
  if (removed.isEmpty) return removed;
  bool isIn(ClientId id) => devices.any((d) => d.clientId == id);
  bool isUntold(ClientId id) =>
      devices.any((d) => d.clientId == id && d.authorRemoved == null);
  final isLooking = aftermath(devices, removed, me) != null;
  final kept = <RemovedDevice>[];
  for (final note in removed) {
    if (isIn(note.clientId)) {
      kept.add(note);
      continue;
    }
    final now = RemovedDevice(
      clientId: note.clientId,
      name: note.name,
      letIn: [
        for (final id in note.letIn)
          if (isIn(id)) id,
      ],
      looked: note.looked || !isLooking,
    );
    if (now.letIn.any(isUntold) || !now.looked) kept.add(now);
  }
  return kept;
}

// A link for another device

/// The names a computer has for itself, which no other device can open.
final _ownNames = RegExp(
  r'^(?:localhost|.+\.localhost|127(?:\.\d+){3}|\[?::1\]?)$',
);
bool isOwnName(String host) => _ownNames.hasMatch(host);

/// Where another device opens the link. [address]: what the service names, or null, and then it is
/// [origin], by which this client reaches the service. `hereOnly`: that is a name of the computer
/// alone.
({String url, bool hereOnly}) linkAt(
  String? address,
  String origin,
  DeviceLinkCode code,
) {
  final url = Uri.parse('${address ?? origin}/pair');
  return (url: '$url#${code.value}', hereOnly: isOwnName(url.host));
}

/// What a client does with the answer to `makeDeviceLink`.
enum LinkAnswer { show, endLink, makeAnother, sendAgain, sayWhy, nothing }

/// [waiting]: the owner is still where the link would stand.
LinkAnswer afterLinkAsked(Reply reply, {required bool waiting}) {
  if (reply is DeviceLinkMade) {
    return waiting ? LinkAnswer.show : LinkAnswer.endLink;
  }
  if (!waiting) return LinkAnswer.nothing;
  // Taken, and no code came: the answer that had it was lost, and the service has none to tell again.
  if (reply is CommandAccepted) return LinkAnswer.makeAnother;
  return reply is CommandRejected && reply.reason == CommandRejectionKnown.busy
      ? LinkAnswer.sendAgain
      : LinkAnswer.sayWhy;
}

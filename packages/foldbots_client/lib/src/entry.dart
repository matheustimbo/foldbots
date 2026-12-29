// How this device gets in, before the socket: what the client asks the service over HTTP, and what
// each answer says of the device.
import 'dart:convert';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'credential.dart';
import 'devices.dart';
import 'files.dart';
import 'state.dart';
import 'transport.dart';

typedef DoorAnswer = ({int status, String body});

enum DoorPath {
  session('/session'),
  upload('/upload'),
  pair('/pair');

  const DoorPath(this.path);
  final String path;
}

/// How the client asks the service about this device.
abstract interface class Door {
  /// Fails when no answer came, when [abort] gave it up, and on a redirect, which would take the
  /// code elsewhere. [token] goes as `Authorization: Bearer`, and nowhere else.
  Future<DoorAnswer> post(
    DoorPath path,
    String body, {
    DeviceToken? token,
    required Abort abort,
  });

  /// The bytes of a file, by `POST /file`. Fails as [post] does, and on more than [fileBytesMax].
  Future<FileAnswer> file(
    String body, {
    DeviceToken? token,
    required Abort abort,
  });
}

/// A door that says which service it is of.
abstract interface class ServiceDoor implements Door {
  Uri get service;
}

/// What a link brought after its `#`: a code, or what is left of one. Whoever has it gets in.
final class Link {
  const Link(this.code);
  final String code;

  @override
  String toString() => 'Link(…)';
}

/// What the client gets this device in with.
final class EntryOptions {
  const EntryOptions({
    required this.door,
    required this.credential,
    required this.name,
    this.link,
    this.inTurn,
  });
  final Door door;
  final DeviceCredential credential;

  /// What this device would call itself, for the owner to take or change.
  final String name;

  /// The link the app was opened by. The client forgets its code as soon as it is of no more use.
  final Link? link;

  /// Runs one at a time what several tabs of one browser may do at once. An app needs none.
  final Future<T> Function<T>(Future<T> Function() run)? inTurn;
}

/// What an answer says of this device.
sealed class Verdict {
  const Verdict();
}

/// It is authorised. [token]: its credential, when the answer brought one.
final class VerdictIn extends Verdict {
  const VerdictIn([this.token]);
  final DeviceToken? token;

  @override
  String toString() => 'VerdictIn(…)';
}

final class VerdictRefused extends Verdict {
  const VerdictRefused(this.why);
  final EntryRefusal why;
}

enum VerdictOpen implements Verdict {
  /// The service is older than the question.
  older,

  /// The answer says nothing of the device, or none came.
  unknown,
}

/// Only a 401 with a reason says that the device is not authorised, a reason this build does not
/// know too. Something else on the way, or on the service's port, may answer 401 as well, and the
/// space is not dropped for that.
Verdict judgeSession(DoorAnswer? answer) => switch (answer) {
  (status: 204, body: _) => const VerdictIn(),
  (status: 404, body: _) => VerdictOpen.older,
  (status: 401, :final body) => _refusedIn(body),
  _ => VerdictOpen.unknown,
};

/// The refusals the contract reads from the status alone. They say nothing of the link.
const _saysNothing = {403, 413, 503};

Verdict judgePair(DoorAnswer? answer) {
  if (answer == null || _saysNothing.contains(answer.status)) {
    return VerdictOpen.unknown;
  }
  if (answer.status != 200) return _refusedIn(answer.body);
  try {
    return VerdictIn(PairAnswer.fromText(answer.body).token);
  } on ContractDecodeError {
    return VerdictOpen.unknown;
  }
}

Verdict _refusedIn(String body) {
  try {
    return VerdictRefused(EntryRefused.fromText(body).reason);
  } on ContractDecodeError {
    return VerdictOpen.unknown;
  }
}

String sessionBody(ClientKey key) =>
    jsonEncode(SessionRequest(key: key).toJson());

/// Null when the link's code has not the shape of one: it was cut short, or is something else.
String? pairBody(Link link, ClientKey key, String name) {
  final body = jsonEncode(
    PairRequest(code: DeviceLinkCode(link.code), key: key, name: name).toJson(),
  );
  try {
    PairRequest.fromText(body);
    return body;
  } on ContractDecodeError {
    return null;
  }
}

/// A refusal that the same link gets past later: the space makes room, or the minute of too many
/// tries ends.
bool canPass(Barred why) =>
    why == const BarredByService(EntryRefusalKnown.tooManyDevices) ||
    why == const BarredByService(EntryRefusalKnown.tooManyAttempts);

/// Takes the link out of the address of a web page, and out of its history entry, as it is read:
/// [replace] gets the address without it. A code never starts with a slash, and the address of a
/// conversation always does.
Link? takeLink(Uri page, void Function(String address) replace) {
  if (page.path != '/pair') return null;
  final hash = page.hasFragment ? page.fragment : '';
  // A conversation leaves the path too: a link pasted over it there would load no page to read it.
  final isLink = !hash.startsWith('/');
  replace('/${page.hasQuery ? '?${page.query}' : ''}${isLink ? '' : '#$hash'}');
  return isLink ? Link(hash) : null;
}

/// What a pairing link says, scanned or pasted by the owner: the service it leads to, and its code.
/// Null for a text that is no such link. A code goes only over HTTPS, or to this computer itself.
({Uri service, Link link})? readPairingLink(String text) {
  final url = Uri.tryParse(text.trim());
  if (url == null || url.host.isEmpty || url.userInfo.isNotEmpty) return null;
  final isSafe =
      url.isScheme('https') || (url.isScheme('http') && isOwnName(url.host));
  if (!isSafe || url.path != '/pair' || url.fragment.isEmpty) return null;
  return (service: Uri.parse(url.origin), link: Link(url.fragment));
}

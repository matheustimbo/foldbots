import 'package:foldbots_client/foldbots_client.dart';

import 'device.dart';
import 'kept_text.dart';

/// The client of the service at [address], with this device's credential for that service and no other.
///
/// It asks the service whether this device is still let in before anything else, at every start: one that was removed
/// learns it there, and forgets what it kept. [name] is what this device would call itself to come in by [link].
/// [inTurn] is for tabs of one browser.
///
/// An app may be paired with one service and then with another, so what it keeps is under the name of the service: what
/// one did not answer is never asked of the other. [named] says another name for it, where something else keeps them
/// apart. [arrived]: this page loaded itself again because another version runs.
Future<FoldClient> clientOf(
  Uri address,
  ThisDevice device,
  CredentialStore store, {
  required String name,
  Link? link,
  Future<T> Function<T>(Future<T> Function() run)? inTurn,
  String Function(String name)? named,
  bool arrived = false,
}) async {
  final origin = httpOf(address).origin;
  final credential = await DeviceCredential.open(store, address);
  KeptText kept(String name) => keptText(device, named == null ? '$name $origin' : named(name));
  return FoldClient(
    webSocketTransport(address, credential),
    origin: origin,
    removed: kept('foldbots.removedDevices'),
    newBot: kept('foldbots.newBot'),
    newChannel: kept('foldbots.newChannel'),
    updatesSeen: kept('foldbots.seenUpdates'),
    arrived: arrived,
    entry: EntryOptions(door: httpDoor(address), credential: credential, name: name, link: link, inTurn: inTurn),
  );
}

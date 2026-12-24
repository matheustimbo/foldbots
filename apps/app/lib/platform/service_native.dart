import 'package:foldbots_client/foldbots_client.dart';

import 'device.dart';
import 'kept_text.dart';

/// The client of the service that this device is paired with. Null: nothing says where the service is.
///
/// The page that takes a link, and the safe place for the credential it gives, are still to be made. Until then
/// `--dart-define=FOLDBOTS_SERVICE=<address>` names a service for a try, with a key that lasts until the app closes.
Future<FoldClient?> openClient(ThisDevice device) async {
  final address = serviceAddress(const [String.fromEnvironment('FOLDBOTS_SERVICE')], Uri.parse('https://localhost'));
  return address == null ? null : clientOf(address, device, MemoryCredentialStore());
}

/// The client of the service at [address]. An app may be paired with one service and then with another, so what it keeps
/// is under the name of the service: what one did not answer is never asked of the other.
Future<FoldClient> clientOf(Uri address, ThisDevice device, CredentialStore store) async {
  final origin = httpOf(address).origin;
  return FoldClient(
    webSocketTransport(address, await DeviceCredential.open(store, address)),
    origin: origin,
    removed: keptText(device, 'foldbots.removedDevices $origin'),
    newBot: keptText(device, 'foldbots.newBot $origin'),
    newChannel: keptText(device, 'foldbots.newChannel $origin'),
  );
}

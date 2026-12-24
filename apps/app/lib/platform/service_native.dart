import 'package:foldbots_client/foldbots_client.dart';

import 'device.dart';
import 'kept_text.dart';

/// The client of the service that this device is paired with. Null: nothing says where the service is.
///
/// The page that takes a link, and the safe place for the credential it gives, are still to be made. Until then
/// `--dart-define=FOLDBOTS_SERVICE=<address>` names a service for a try, with a key that lasts until the app closes.
Future<FoldClient?> openClient(ThisDevice device) async {
  final address = serviceAddress(const [String.fromEnvironment('FOLDBOTS_SERVICE')], Uri.parse('https://localhost'));
  if (address == null) return null;
  final credential = await DeviceCredential.open(MemoryCredentialStore());
  return FoldClient(
    webSocketTransport(address, credential),
    origin: httpOf(address).origin,
    removed: keptText(device, 'foldbots.removedDevices'),
    newBot: keptText(device, 'foldbots.newBot'),
    newChannel: keptText(device, 'foldbots.newChannel'),
  );
}

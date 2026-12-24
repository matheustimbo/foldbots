// Compiled by `scripts/client-dart.sh` to prove that the package builds for a browser. Nobody runs it.
import 'package:foldbots_client/browser.dart';
import 'package:foldbots_client/foldbots_client.dart';

Future<void> main() async {
  final address = serviceAddress(const ['/service'], Uri.base);
  if (address == null) return;
  final credential = await DeviceCredential.open(
    const BrowserCredentialStore(),
    address,
  );
  FoldClient(
    webSocketTransport(address, credential),
    entry: EntryOptions(
      door: httpDoor(address),
      credential: credential,
      name: 'Browser',
      inTurn: oneTabAtATime,
    ),
  ).start();
}

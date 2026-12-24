import 'package:app/app.dart';
import 'package:app/platform/device_native.dart' if (dart.library.js_interop) 'package:app/platform/device_web.dart';
import 'package:app/routes/history_memory.dart' if (dart.library.js_interop) 'package:app/routes/history_web.dart';
import 'package:flutter/widgets.dart';
import 'package:foldbots_client/foldbots_client.dart';
import 'package:foldbots_client/testing.dart';

import '../kit.dart';

/// What the door says, to look at: `flutter run -t test/screens/entry_demo.dart`, at `#/porta-<state>`. Any other place
/// has the space, with a few devices.
void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final state = switch (Uri.base.fragment.split('porta-')) {
    [_, final name] => _door(name),
    _ => space([bot('Bento')]).copyWith(
      devices: (
        [
          for (final name in ['A', 'B', 'C', 'D']) device(name),
        ],
      ),
    ),
  };
  runApp(FoldBotsApp(client: FakeClient(state), history: deviceHistory(), device: openDevice()));
}

ClientState _door(String name) => ClientState(
  status: ConnectionStatus.offline,
  entry: switch (name) {
    'entrar' => const EntryNaming('Chrome no Android'),
    'entrando' => const EntryPairing('Chrome no Android'),
    'ja-dentro' => const EntryAlreadyIn(),
    'sem-link' => _barred(EntryRefusalKnown.notPaired),
    'usado' => _barred(EntryRefusalKnown.linkUsed),
    'tentativas' => _barred(EntryRefusalKnown.tooManyAttempts),
    'removido' => _barred(EntryRefusalKnown.deviceRemoved, others: true),
    'ultimo' => _barred(EntryRefusalKnown.deviceRemoved, others: false),
    _ => null,
  },
);

EntryBarred _barred(EntryRefusal why, {bool? others}) =>
    EntryBarred(BarredByService(why), lostText: false, others: others);

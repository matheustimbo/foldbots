import 'package:foldbots_client/foldbots_client.dart';

import 'device.dart';

/// What the client keeps on the device between two runs of the app, under the names of the React app. A
/// browser keeps them apart by the service that gave the page. Any other device has the service in the name.
KeptText keptText(ThisDevice device, String key) => KeptText(
  // The client asks whether a page that is loaded again would have it.
  read: () => device.stored(key),
  write: (text) => text == null ? device.forget(key) : device.keep(key, text),
  written: () => device.written,
  watch: device.onKeptElsewhere,
);

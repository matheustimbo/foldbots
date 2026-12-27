import 'dart:js_interop';

import 'package:foldbots_client/browser.dart';
import 'package:foldbots_client/foldbots_client.dart';

import 'browser_name.dart';
import 'device.dart';
import 'service.dart';

/// The client of the service that gave this page: it writes its own address in the page. Null: it did not.
Future<FoldClient?> openClient(ThisDevice device) async {
  // Before anything else: the code of a link is not to stay in the address, nor in the history.
  final link = takeLink(Uri.base, (address) => _history.replaceState(null, '', address));
  final said = _document.querySelector('meta[name="foldbots-service"]')?.getAttribute('content');
  final address = serviceAddress([said, const String.fromEnvironment('FOLDBOTS_SERVICE')], Uri.base);
  if (address == null) return null;
  return clientOf(
    address,
    device,
    const BrowserCredentialStore(),
    named: (name) => name, // The React app's names: the browser keeps them apart by the service that gave the page.
    name: browserName(_navigator.userAgent, touches: _navigator.maxTouchPoints),
    link: link,
    inTurn: oneTabAtATime,
    arrived: ThisDevice.takeArrival(device),
  );
}

@JS('document')
external _Document get _document;
@JS('history')
external _History get _history;
@JS('navigator')
external _Navigator get _navigator;

extension type _Document(JSObject _) implements JSObject {
  external _Element? querySelector(String selectors);
}

extension type _Element(JSObject _) implements JSObject {
  external String? getAttribute(String name);
}

extension type _History(JSObject _) implements JSObject {
  external void replaceState(JSAny? state, String unused, String address);
}

extension type _Navigator(JSObject _) implements JSObject {
  external String get userAgent;
  external int get maxTouchPoints;
}

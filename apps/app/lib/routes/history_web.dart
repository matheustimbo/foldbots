import 'dart:ui_web' as web;

import 'history.dart';

PageHistory deviceHistory() {
  // The engine writes routes of its own in the address unless it is told that nobody does.
  web.urlStrategy = null;
  return _BrowserHistory();
}

/// The browser's history.
final class _BrowserHistory implements PageHistory {
  final _page = const web.BrowserPlatformLocation();

  @override
  String get hash => _page.hash;
  @override
  String? get cameFrom => switch (_page.state) {
    final String hash => hash,
    _ => null,
  };
  @override
  void push(String hash, {required String cameFrom}) => _page.pushState(cameFrom, '', hash);
  @override
  void replace(String hash, {required String? cameFrom}) => _page.replaceState(cameFrom, '', hash);
  @override
  void back() => _page.go(-1);

  /// The browser says `popstate` for a hash typed over this one too.
  @override
  void listen(void Function() moved) => _page.addPopStateListener((_) => moved());
}

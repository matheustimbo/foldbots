import 'dart:async';
import 'dart:io';

/// A network with nobody on it, which notes who is asked for. Nothing leaves this computer.
final class Nobody extends HttpOverrides {
  Nobody(this.asked, {this.hangs = false});

  /// Nobody says so either, as with a computer that is off: each request waits for ever.
  final bool hangs;
  final List<Uri> asked;

  @override
  HttpClient createHttpClient(SecurityContext? context) => _NobodyClient(asked, hangs: hangs);
}

final class _NobodyClient implements HttpClient {
  _NobodyClient(this._asked, {required this.hangs});
  final bool hangs;
  final List<Uri> _asked;
  Completer<HttpClientRequest>? _waiting;

  @override
  Future<HttpClientRequest> openUrl(String method, Uri url) {
    _asked.add(url);
    if (hangs) return (_waiting = Completer()).future;
    return Future.error(const SocketException('nobody'));
  }

  @override
  Future<HttpClientRequest> postUrl(Uri url) => openUrl('POST', url);
  @override
  Future<HttpClientRequest> getUrl(Uri url) => openUrl('GET', url);
  @override
  void close({bool force = false}) {
    if (_waiting case final waiting? when force && !waiting.isCompleted) {
      waiting.completeError(const SocketException('given up'));
    }
  }

  /// How it is set up is nothing here.
  @override
  Object? noSuchMethod(Invocation it) => null;
}

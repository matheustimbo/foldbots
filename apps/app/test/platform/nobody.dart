import 'dart:io';

/// A network with nobody on it, which notes who is asked for. Nothing leaves this computer.
final class Nobody extends HttpOverrides {
  Nobody(this.asked);
  final List<Uri> asked;

  @override
  HttpClient createHttpClient(SecurityContext? context) => _NobodyClient(asked);
}

final class _NobodyClient implements HttpClient {
  _NobodyClient(this._asked);
  final List<Uri> _asked;

  @override
  Future<HttpClientRequest> openUrl(String method, Uri url) {
    _asked.add(url);
    return Future.error(const SocketException('nobody'));
  }

  @override
  Future<HttpClientRequest> postUrl(Uri url) => openUrl('POST', url);
  @override
  Future<HttpClientRequest> getUrl(Uri url) => openUrl('GET', url);
  @override
  void close({bool force = false}) {}

  /// How it is set up is nothing here.
  @override
  Object? noSuchMethod(Invocation it) => null;
}

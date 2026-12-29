// The service over the sockets of an app: a WebSocket, one frame of the contract per text message,
// and HTTP before it. The client says who it is with its key, as a subprotocol, and shows its token.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data' show BytesBuilder, Uint8List;

import 'package:foldbots_client_contract/foldbots_client_contract.dart';

import 'address.dart';
import 'credential.dart';
import 'devices.dart' show isOwnName;
import 'entry.dart';
import 'files.dart';
import 'transport.dart';

/// A normal end (RFC 6455, 7.4.1).
const _normal = 1000;

/// More than any answer of the door has.
const _answerMaxBytes = 64 * 1024;

/// A client that talks to the host of [service] and to no other. A redirect would take the code or
/// the token elsewhere, and without TLS whoever is on the way to another computer reads both, and the
/// token that a link gives. So nothing at all is said there.
HttpClient _onlyTo(Uri service) => HttpClient()
  ..findProxy = ((_) => 'DIRECT')
  ..connectionFactory = (url, _, _) async {
    if (url.origin != service.origin) {
      throw const HttpException('not the service');
    }
    if (!url.isScheme('https') && !isOwnName(url.host)) {
      throw const HttpException('another computer, and no TLS');
    }
    // A cast, for the two tasks have no type in common that says a socket.
    return url.isScheme('https')
        ? await SecureSocket.startConnect(url.host, url.port)
        : await Socket.startConnect(url.host, url.port);
  };

Transport webSocketTransport(Uri address, DeviceCredential credential) =>
    _IoTransport(address, credential);

final class _IoTransport implements Transport {
  _IoTransport(Uri address, this._credential)
    // Dart takes a WebSocket's address without a port for one of port 0, and says so to the service.
    : _address = address.hasPort
          ? address
          : address.replace(port: address.isScheme('wss') ? 443 : 80) {
    _credential.checkIsFor(_address);
  }
  final Uri _address;
  final DeviceCredential _credential;

  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) async {
    final client = _onlyTo(httpOf(_address));
    abort.onGiven(() => client.close(force: true));
    final token = _credential.token;
    try {
      final socket = await WebSocket.connect(
        _address.toString(),
        protocols: [subprotocol, '$clientKeyPrefix${_credential.key.value}'],
        headers: {
          if (token != null)
            HttpHeaders.authorizationHeader: 'Bearer ${token.value}',
        },
        customClient: client,
      );
      if (abort.isGiven) {
        unawaited(socket.close(_normal));
        throw const HttpException('given up before the socket opened');
      }
      return _IoConnection(socket, handlers);
    } finally {
      client.close(); // the socket is no longer its own
    }
  }
}

final class _IoConnection implements Connection {
  _IoConnection(this._socket, this._handlers) {
    _socket.listen(
      _heard,
      onError: (
        Object _,
      ) {}, // an end always comes after, and says all there is to know
      onDone: () => _end(_socket.closeReason ?? ''),
    );
  }
  final WebSocket _socket;
  final TransportHandlers _handlers;

  /// This side ended it, or it already told of its end.
  bool _isOver = false;

  void _heard(Object? data) {
    if (_isOver) return;
    if (data is String) {
      _handlers.frame(data);
      return;
    }
    // The contract travels as text. What this holds is unknown, so the connection starts over.
    _end('');
    unawaited(_socket.close(_normal));
  }

  void _end(String reason) {
    if (_isOver) return;
    _isOver = true;
    _handlers.closed(reason);
  }

  @override
  void send(String text) {
    if (!_isOver && _socket.readyState == WebSocket.open) _socket.add(text);
  }

  @override
  void close() {
    _isOver = true;
    unawaited(_socket.close(_normal));
  }
}

/// The door of the service whose socket is at [service].
Door httpDoor(Uri service) => _IoDoor(httpOf(service));

final class _IoDoor implements ServiceDoor {
  _IoDoor(this.service);
  @override
  final Uri service;

  @override
  Future<DoorAnswer> post(
    DoorPath path,
    String body, {
    DeviceToken? token,
    required Abort abort,
  }) async {
    final (:status, :bytes) = await _post(
      path.path,
      body,
      _answerMaxBytes,
      token,
      abort,
    );
    return (status: status, body: utf8.decode(bytes, allowMalformed: true));
  }

  @override
  Future<FileAnswer> file(
    String body, {
    DeviceToken? token,
    required Abort abort,
  }) => _post('/file', body, fileBytesMax, token, abort);

  Future<({int status, Uint8List bytes})> _post(
    String path,
    String body,
    int most,
    DeviceToken? token,
    Abort abort,
  ) async {
    final client = _onlyTo(service);
    abort.onGiven(() => client.close(force: true));
    try {
      final request = await client.postUrl(service.resolve(path));
      request
        ..followRedirects = false
        ..headers.set(HttpHeaders.contentTypeHeader, 'application/json');
      if (token != null) {
        request.headers.set(
          HttpHeaders.authorizationHeader,
          'Bearer ${token.value}',
        );
      }
      request.add(utf8.encode(body));
      final response = await request.close();
      // `isRedirect` counts only what may be followed, which after a POST is a 303 alone.
      if (response.statusCode ~/ 100 == 3) {
        throw const HttpException('a redirect');
      }
      final bytes = BytesBuilder(copy: false);
      await for (final part in response) {
        bytes.add(part);
        if (bytes.length > most) {
          throw const HttpException('too long an answer');
        }
      }
      return (status: response.statusCode, bytes: bytes.takeBytes());
    } finally {
      client.close(force: true);
    }
  }
}

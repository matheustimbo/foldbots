// A WebSocket server on 127.0.0.1 that can break the protocol on purpose, one that never answers,
// and an HTTP one that says what it was asked.
import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:foldbots_client/foldbots_client.dart';

const _guid = '258EAFA5-E914-47DA-95CA-C5AB0DC85B11';

final class SocketServer {
  SocketServer._(this._server, this._onConnection) {
    _server.listen((socket) => ServerConnection._(socket, this));
  }

  static Future<SocketServer> serve(
    ConnectionHandlers Function(ServerConnection connection) onConnection,
  ) async => SocketServer._(
    await ServerSocket.bind(InternetAddress.loopbackIPv4, 0),
    onConnection,
  );

  final ServerSocket _server;
  final ConnectionHandlers Function(ServerConnection connection) _onConnection;
  final _sockets = <Socket>{};

  late final address = Uri.parse('ws://127.0.0.1:${_server.port}/service');

  Future<void> close() async {
    await _server.close();
    for (final socket in _sockets.toList()) {
      socket.destroy();
    }
  }
}

typedef ConnectionHandlers = ({
  void Function(String text) text,
  void Function()? closed,
});

final class ServerConnection {
  ServerConnection._(this._socket, this._server) {
    _server._sockets.add(_socket);
    unawaited(_socket.done.then((_) {}, onError: (_) {}));
    _socket.listen(
      _heard,
      onError: (_) => _over(),
      onDone: _over,
      cancelOnError: true,
    );
  }
  final Socket _socket;
  final SocketServer _server;
  var _held = Uint8List(0);
  ConnectionHandlers? _handlers;
  bool _isOver = false;
  bool _isDropped = false;

  /// This side asked for the end, so the client's word of it is the answer.
  bool _isClosing = false;

  /// The headers of its first request, by their names in small letters.
  final headers = <String, String>{};

  /// The key the client offers as a subprotocol.
  String get key => headers['sec-websocket-protocol']!
      .split(',')
      .map((p) => p.trim())
      .firstWhere((p) => p.startsWith(clientKeyPrefix))
      .substring(clientKeyPrefix.length);

  void _over() {
    if (_isOver) return;
    _isOver = true;
    _server._sockets.remove(_socket);
    _socket.destroy();
    _handlers?.closed?.call();
  }

  void _heard(Uint8List bytes) {
    _held = Uint8List.fromList([..._held, ...bytes]);
    if (_handlers == null) {
      final text = latin1.decode(_held);
      final end = text.indexOf('\r\n\r\n');
      if (end < 0) return;
      _held = _held.sublist(end + 4);
      for (final line in text.substring(0, end).split('\r\n').skip(1)) {
        final colon = line.indexOf(':');
        headers[line.substring(0, colon).toLowerCase()] = line
            .substring(colon + 1)
            .trim();
      }
      final accept = base64.encode(
        sha1
            .convert(ascii.encode('${headers['sec-websocket-key']}$_guid'))
            .bytes,
      );
      _write(
        ascii.encode(
          'HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\n'
          'Connection: Upgrade\r\nSec-WebSocket-Accept: $accept\r\n'
          'Sec-WebSocket-Protocol: $subprotocol\r\n\r\n',
        ),
      );
      _handlers = _server._onConnection(this);
    }
    _frames();
  }

  // A frame of a client: two bytes, the rest of a length over 125, four bytes of mask, the text.
  void _frames() {
    while (_held.length >= 2) {
      final data = ByteData.sublistView(_held);
      final short = _held[1] & 0x7f;
      final mask = switch (short) {
        126 => 4,
        127 => 10,
        _ => 2,
      };
      if (_held.length < mask + 4) return;
      final length = switch (short) {
        126 => data.getUint16(2),
        127 => data.getUint64(2),
        _ => short,
      };
      final from = mask + 4;
      if (_held.length < from + length) return;
      final body = [
        for (var i = 0; i < length; i++) _held[from + i] ^ _held[mask + i % 4],
      ];
      final code = _held[0] & 0x0f;
      _held = _held.sublist(from + length);
      if (code == 1) _handlers!.text(utf8.decode(body));
      if (code == 8) {
        if (!_isClosing) _frame(0x88, const []);
        _over();
        return;
      }
    }
  }

  void _write(List<int> bytes) {
    if (!_isOver && !_isDropped) _socket.add(bytes);
  }

  void _frame(int head, List<int> body) => _write([
    head,
    if (body.length < 126)
      body.length
    else if (body.length < 65536) ...[
      126,
      ...Uint8List(2)..buffer.asByteData().setUint16(0, body.length),
    ] else ...[
      127,
      ...Uint8List(8)..buffer.asByteData().setUint64(0, body.length),
    ],
    ...body,
  ]);

  void send(String text) => _frame(0x81, utf8.encode(text));
  void sendBinary(List<int> bytes) => _frame(0x82, bytes);
  void sendRaw(List<int> bytes) => _write(bytes);
  void ping() => _frame(0x89, const [1]);

  /// One message in fragments of [size] bytes.
  void sendInPieces(String text, int size) {
    final bytes = utf8.encode(text);
    for (var at = 0; at < bytes.length; at += size) {
      final end = at + size;
      final isLast = end >= bytes.length;
      _frame(
        (isLast ? 0x80 : 0) | (at == 0 ? 1 : 0),
        bytes.sublist(at, isLast ? bytes.length : end),
      );
    }
  }

  void close(int code, String reason) {
    _frame(0x88, [code >> 8, code & 0xff, ...utf8.encode(reason)]);
    _isClosing = true;
  }

  /// Cuts the connection once what was written is out. Nothing is written after it.
  void drop() {
    if (_isDropped || _isOver) return;
    _isDropped = true;
    unawaited(_socket.flush().then((_) => _over(), onError: (_) => _over()));
  }
}

/// Takes connections and never answers.
final class SilentServer {
  SilentServer._(this._server) {
    _server.listen((socket) {
      accepted++;
      open++;
      unawaited(socket.done.then((_) {}, onError: (_) {}));
      void over() {
        if (!_open.remove(socket)) return;
        open--;
        socket.destroy();
      }

      _open.add(socket);
      socket.listen((_) {}, onError: (_) => over(), onDone: over);
    });
  }
  static Future<SilentServer> serve() async =>
      SilentServer._(await ServerSocket.bind(InternetAddress.loopbackIPv4, 0));

  final ServerSocket _server;
  final _open = <Socket>{};
  int accepted = 0;
  int open = 0;

  late final address = Uri.parse('ws://127.0.0.1:${_server.port}/service');

  Future<void> close() async {
    await _server.close();
    for (final socket in _open.toList()) {
      socket.destroy();
    }
  }
}

/// What a [DoorServer] was asked.
typedef Asked = ({
  String method,
  String path,
  String? type,
  String? authorization,
  String body,
});

/// Answers every request alike, or sends every POST to another place.
final class DoorServer {
  DoorServer._(this._server);
  static Future<DoorServer> serve(
    int status, {
    Map<String, String> headers = const {},
    String body = '',
    Uri? redirectsTo,
  }) async {
    final server = DoorServer._(
      await HttpServer.bind(InternetAddress.loopbackIPv4, 0),
    );
    server._server.listen((request) async {
      server.heard.add((
        method: request.method,
        path: request.uri.path,
        type: request.headers.value('content-type'),
        authorization: request.headers.value('authorization'),
        body: await utf8.decodeStream(request),
      ));
      headers.forEach(request.response.headers.set);
      if (redirectsTo != null && request.method == 'POST') {
        await request.response.redirect(redirectsTo, status: 307);
        return;
      }
      request.response.statusCode = status;
      request.response.write(body);
      await request.response.close().then((_) {}, onError: (_) {});
    });
    return server;
  }

  final HttpServer _server;
  final heard = <Asked>[];
  late final address = Uri.parse('ws://127.0.0.1:${_server.port}/service');
  Future<void> close() => _server.close(force: true);
}

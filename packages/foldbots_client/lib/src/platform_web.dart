// The service over the browser's own socket and `fetch`. The browser sends its cookie by itself, so
// no token is here.
import 'dart:async';
import 'dart:js_interop';
import 'dart:typed_data';

import 'package:foldbots_client_contract/foldbots_client_contract.dart';
import 'package:web/web.dart' as web;

import 'address.dart';
import 'credential.dart';
import 'entry.dart';
import 'files.dart';
import 'transport.dart';

/// A normal end (RFC 6455, 7.4.1): the only code a page may give besides its own.
const _normal = 1000;

Transport webSocketTransport(Uri address, DeviceCredential credential) =>
    _WebTransport(address, credential);

final class _WebTransport implements Transport {
  _WebTransport(this._address, this._credential) {
    _credential.checkIsFor(_address);
  }
  final Uri _address;
  final DeviceCredential _credential;

  @override
  Future<Connection> connect(TransportHandlers handlers, Abort abort) {
    final opened = Completer<Connection>();
    final socket = web.WebSocket(
      _address.toString(),
      [subprotocol.toJS, '$clientKeyPrefix${_credential.key.value}'.toJS].toJS,
    );
    final connection = _WebConnection(socket, handlers);
    void fail(String why) {
      if (!opened.isCompleted) opened.completeError(StateError(why));
    }

    abort.onGiven(() {
      if (opened.isCompleted) return;
      connection.close();
      fail('given up before the socket opened');
    });
    socket
      ..onopen = ((web.Event _) {
        if (!opened.isCompleted) opened.complete(connection);
      }).toJS
      ..onmessage = ((web.MessageEvent event) => connection._heard(
        event.data,
      )).toJS
      // An error always comes with a close, which says all there is to know.
      ..onclose = ((web.CloseEvent event) {
        fail('the socket closed');
        connection._end(event.reason);
      }).toJS;
    return opened.future;
  }
}

final class _WebConnection implements Connection {
  _WebConnection(this._socket, this._handlers);
  final web.WebSocket _socket;
  final TransportHandlers _handlers;

  /// This side ended it, or it already told of its end.
  bool _isOver = false;

  void _heard(JSAny? data) {
    if (_isOver) return;
    if (data.isA<JSString>()) {
      _handlers.frame((data! as JSString).toDart);
      return;
    }
    // The contract travels as text. What this holds is unknown, so the connection starts over.
    _end('');
    _socket.close(_normal);
  }

  void _end(String reason) {
    if (_isOver) return;
    _isOver = true;
    _handlers.closed(reason);
  }

  @override
  void send(String text) {
    if (!_isOver && _socket.readyState == web.WebSocket.OPEN) {
      _socket.send(text.toJS);
    }
  }

  @override
  void close() {
    _isOver = true;
    _socket.close(_normal);
  }
}

/// The door of the service whose socket is at [service].
Door httpDoor(Uri service) => _WebDoor(httpOf(service));

final class _WebDoor implements ServiceDoor {
  _WebDoor(this.service);
  @override
  final Uri service;

  @override
  Future<DoorAnswer> post(
    DoorPath path,
    String body, {
    DeviceToken? token,
    required Abort abort,
  }) async {
    final response = await _post(path.path, body, abort);
    return (
      status: response.status,
      body: (await response.text().toDart).toDart,
    );
  }

  @override
  Future<FileAnswer> file(
    String body, {
    DeviceToken? token,
    required Abort abort,
  }) async {
    final response = await _post('/file', body, abort);
    final said = int.tryParse(response.headers.get('content-length') ?? '');
    if (said != null && said > fileBytesMax) {
      throw StateError('too long an answer');
    }
    final bytes = (await response.arrayBuffer().toDart).toDart;
    if (bytes.lengthInBytes > fileBytesMax) {
      throw StateError('too long an answer');
    }
    return (status: response.status, bytes: Uint8List.view(bytes));
  }

  Future<web.Response> _post(String path, String body, Abort abort) {
    final asking = web.AbortController();
    // ignore: unnecessary_lambdas, a member of the browser's cannot be torn off
    abort.onGiven(() => asking.abort());
    return web.window
        .fetch(
          service.resolve(path).toString().toJS,
          web.RequestInit(
            method: 'POST',
            headers: {'content-type': 'application/json'}.jsify()! as JSObject,
            body: body.toJS,
            cache: 'no-store',
            redirect: 'error', // a redirect would take the code elsewhere
            signal: asking.signal,
          ),
        )
        .toDart;
  }
}
